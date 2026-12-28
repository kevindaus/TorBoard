//! This computer's copy of one community, and the owner's choices about it.

use crate::segment;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    fs,
    sync::{Arc, atomic::AtomicBool},
};
use torboard_core::{
    Account, AccountId, Body, Community, Error, Kind, Outcome, Record, RecordId, Time,
    discover::Link,
    manifest::{Manifest, SegmentInfo},
    record::{Genesis, Reference},
    time::DAY,
};
use torboard_store::{Folder, Home, Lock};

/// How long an account counts as new, measured from when this peer first saw it.
pub const NEW_ACCOUNT_DAYS: i64 = 7;
/// References on a community card.
pub const CARD_REFERENCES: usize = 64;

/// The owner's choices. Never shared.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    /// Hidden from the owner only. Still passed on to others.
    pub blocked: BTreeSet<AccountId>,
    /// Never hidden by a block list.
    pub followed: BTreeSet<AccountId>,
    /// Publishers of the block lists the owner follows.
    pub lists: BTreeSet<AccountId>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    joined: Option<Time>,
    accounts: BTreeMap<AccountId, Time>,
}

#[derive(Debug, Default)]
pub struct Received {
    pub added: Vec<Arc<Record>>,
    /// From accounts on a list the owner follows.
    pub refused: usize,
    pub waiting: usize,
    /// Broken or forged. The sender should have known better.
    pub bad: Vec<Error>,
}

/// Why an account's posts are hidden.
#[derive(Debug, Clone, PartialEq)]
pub enum Hidden {
    Blocked,
    Listed { list: String, publisher: AccountId, reason: String },
}

/// A community's founding record and top references, as sent between peers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardLines {
    pub genesis: String,
    pub references: Vec<String>,
}

pub struct Replica {
    pub community: Community,
    pub settings: Settings,
    folder: Folder,
    me: Option<AccountId>,
    seen: Seen,
    recent_at: u64,
    segments: BTreeSet<String>,
    sealed: HashSet<RecordId>,
    /// Records turned down, so that they are not fetched again on every sync.
    skipped: HashSet<RecordId>,
}

impl Replica {
    /// Creates a community. Solves the joining puzzle first.
    pub fn found(home: &Home, account: &Account, genesis: Genesis, now: Time) -> Result<Self> {
        let record =
            Community::found(genesis, account, now, &AtomicBool::new(false))?.context("the puzzle was cancelled")?;
        Self::join(home, &record.line, Some(account.id()), now)
    }

    /// Starts an empty copy from a genesis received from someone else.
    pub fn join(home: &Home, genesis: &str, me: Option<AccountId>, now: Time) -> Result<Self> {
        let id = Community::new(genesis)?.id;
        let folder = home.folder(&id);
        folder.create(genesis)?;
        let mut replica = Self::open(home, &id, me)?;
        let _lock = replica.folder.lock()?;
        if replica.seen.joined.is_none() {
            replica.seen.joined = Some(now);
            let founder = replica.community.genesis.founder;
            replica.seen.accounts.insert(founder, now);
            replica.save_seen()?;
        }
        drop(_lock);
        Ok(replica)
    }

    pub fn open(home: &Home, id: &RecordId, me: Option<AccountId>) -> Result<Self> {
        let folder = home.folder(id);
        let genesis = folder.genesis().with_context(|| format!("no copy of community {id} here"))?;
        let community = Community::new(&genesis)?;
        ensure!(community.id == *id, "genesis.json belongs to another community");
        let mut replica = Self {
            community,
            settings: Settings::default(),
            seen: folder.load("seen.json")?,
            folder,
            me,
            recent_at: 0,
            segments: BTreeSet::new(),
            sealed: HashSet::new(),
            skipped: HashSet::new(),
        };
        replica.refresh(Time::now())?;
        Ok(replica)
    }

    pub fn folder(&self) -> &Folder {
        &self.folder
    }

    /// Picks up what other programs using the same folder have changed.
    pub fn refresh(&mut self, now: Time) -> Result<Vec<Arc<Record>>> {
        let folder = self.folder.clone();
        let lock = folder.lock()?;
        self.refresh_locked(&lock, now)
    }

    fn refresh_locked(&mut self, _: &Lock, now: Time) -> Result<Vec<Arc<Record>>> {
        let settings = self.folder.load("settings.json")?;
        if self.settings != settings {
            self.settings = settings;
            self.skipped.clear();
        }
        let mut added = Vec::new();
        for name in self.folder.segments()? {
            if self.segments.contains(&name) {
                continue;
            }
            // Sealing moves records out of recent.jsonl, so read that again too.
            self.recent_at = 0;
            let bytes = fs::read(self.folder.segment_path(&name))?;
            let hash = segment::hash_in_name(&name).with_context(|| format!("{name} has no hash in its name"))?;
            let records = segment::verify(&bytes, &hash, &self.community).with_context(|| format!("segment {name}"))?;
            self.sealed.extend(records.iter().map(|r| r.id));
            self.segments.insert(name);
            added.extend(self.take(records, now).added);
        }
        if self.folder.recent_len() < self.recent_at {
            self.recent_at = 0;
        }
        let (lines, at) = self.folder.recent(self.recent_at)?;
        self.recent_at = at;
        // A line damaged on disk is skipped. Sync fetches the record again.
        added.extend(self.take(lines.iter().filter_map(|l| Record::parse(l).ok()), now).added);
        self.note_seen(&added, now)?;
        Ok(added)
    }

    /// Checks records from another peer and stores the good ones.
    pub fn receive(&mut self, lines: &[String], now: Time) -> Result<Received> {
        let folder = self.folder.clone();
        let lock = folder.lock()?;
        self.refresh_locked(&lock, now)?;
        let mut bad = Vec::new();
        let mut refused = 0;
        let mut good = Vec::new();
        let refusing = self.refusing();
        for line in lines {
            match Record::parse(line) {
                Ok(record) if refusing.contains_key(&record.author()) => {
                    refused += 1;
                    self.skipped.insert(record.id);
                }
                Ok(record) => good.push(record),
                Err(error) => bad.push(error),
            }
        }
        let mut received = self.take(good, now);
        received.bad.extend(bad);
        received.refused = refused;
        self.keep(&received.added, now)?;
        Ok(received)
    }

    fn take(&mut self, records: impl IntoIterator<Item = Record>, now: Time) -> Received {
        let mut received = Received::default();
        for record in records {
            match self.community.insert(record, now) {
                Ok(Outcome::Added(added)) => received.added.extend(added),
                Ok(Outcome::Waiting(_) | Outcome::Early) => received.waiting += 1,
                Ok(Outcome::Known) => {}
                Err(error) => received.bad.push(error),
            }
        }
        received
    }

    fn keep(&mut self, added: &[Arc<Record>], now: Time) -> Result<()> {
        if !added.is_empty() {
            let lines: Vec<_> = added.iter().map(|r| r.line.as_str()).collect();
            self.recent_at = self.folder.append(self.recent_at, &lines)?;
            self.note_seen(added, now)?;
        }
        Ok(())
    }

    fn note_seen(&mut self, added: &[Arc<Record>], now: Time) -> Result<()> {
        let before = self.seen.accounts.len();
        for record in added {
            self.seen.accounts.entry(record.author()).or_insert(now);
        }
        if self.seen.accounts.len() > before { self.save_seen() } else { Ok(()) }
    }

    fn save_seen(&mut self) -> Result<()> {
        let saved: Seen = self.folder.load("seen.json")?;
        self.seen.joined = self.seen.joined.into_iter().chain(saved.joined).min();
        for (account, time) in saved.accounts {
            let first = self.seen.accounts.entry(account).or_insert(time);
            *first = time.min(*first);
        }
        Ok(self.folder.save("seen.json", &self.seen)?)
    }

    /// Writes a record as this account. Solves the puzzle without holding the
    /// lock, and starts over if the account posted elsewhere meanwhile.
    pub fn write(&mut self, account: &Account, body: Body, now: Time) -> Result<Arc<Record>> {
        let folder = self.folder.clone();
        loop {
            self.refresh(now)?;
            let draft = self.community.draft(&account.id(), now);
            let record =
                draft.finish(account, body.clone(), &AtomicBool::new(false))?.context("the puzzle was cancelled")?;
            let lock = folder.lock()?;
            self.refresh_locked(&lock, now)?;
            if self.community.draft(&account.id(), now).previous != record.header.previous {
                continue;
            }
            let id = record.id;
            let received = self.take([record], now);
            if let Some(error) = received.bad.into_iter().next() {
                return Err(error.into());
            }
            self.keep(&received.added, now)?;
            return self.community.get(&id).cloned().context("the record was not accepted");
        }
    }

    pub fn change_settings(&mut self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let _lock = self.folder.lock()?;
        self.settings = self.folder.load("settings.json")?;
        change(&mut self.settings);
        Ok(self.folder.save("settings.json", &self.settings)?)
    }

    /// Whether this peer passes everything on. Such peers are what keeps
    /// unpopular accounts reachable.
    pub fn is_unfiltered(&self) -> bool {
        self.settings.lists.is_empty()
    }

    /// Accounts this peer neither stores nor passes on, because a followed list
    /// names them.
    fn refusing(&self) -> HashMap<AccountId, Hidden> {
        let mut refusing = HashMap::new();
        for publisher in &self.settings.lists {
            let Some((_, list)) = self.community.blocklist(publisher) else { continue };
            for entry in &list.entries {
                if Some(entry.account) != self.me && !self.settings.followed.contains(&entry.account) {
                    refusing.entry(entry.account).or_insert_with(|| Hidden::Listed {
                        list: list.title.clone(),
                        publisher: *publisher,
                        reason: entry.reason.clone(),
                    });
                }
            }
        }
        refusing
    }

    /// Accounts hidden from the owner, and why.
    pub fn hidden(&self) -> HashMap<AccountId, Hidden> {
        let mut hidden = self.refusing();
        hidden.extend(self.settings.blocked.iter().map(|a| (*a, Hidden::Blocked)));
        hidden
    }

    /// How many of an account's records this peer passes on by now. `None`
    /// means all of them.
    fn allowance(&self, account: &AccountId, split: bool, now: Time) -> Option<usize> {
        let joined = self.seen.joined.unwrap_or(now);
        let first = self.seen.accounts.get(account).copied().unwrap_or(now);
        let age = (now.0 - first.0).max(0);
        let peer_is_new = now.0 - joined.0 < NEW_ACCOUNT_DAYS * DAY;
        let account_is_new = age < NEW_ACCOUNT_DAYS * DAY;
        // An account that signs two histories could dodge the rising cost, so
        // the daily limit never ends for it.
        if Some(*account) == self.me || !split && (peer_is_new || !account_is_new) {
            return None;
        }
        Some(self.community.genesis.new_account_posts_per_day as usize * (1 + age / DAY) as usize)
    }

    /// The records this peer passes on. The rest are kept back, not lost.
    pub fn offered(&self, only_lists: bool, now: Time) -> Vec<(Time, RecordId)> {
        let refusing = self.refusing();
        let split = self.community.split_accounts();
        let mut offered = Vec::new();
        for account in self.community.accounts().filter(|a| !refusing.contains_key(a)) {
            let allowance = self.allowance(account, split.contains(account), now).unwrap_or(usize::MAX);
            let records = self.community.by_author(account).take(allowance);
            offered.extend(records.filter(|r| !only_lists || r.header.kind == Kind::Blocklist).map(|r| r.order()));
        }
        offered
    }

    /// Leaves out records already held or turned down.
    pub fn wanted(&self, ids: Vec<RecordId>) -> Vec<RecordId> {
        ids.into_iter().filter(|id| !self.community.knows(id) && !self.skipped.contains(id)).collect()
    }

    /// Whether a record that just arrived may be passed on right away.
    pub fn passes_on(&self, record: &Record, now: Time) -> bool {
        let author = record.author();
        let split = self.community.split_accounts().contains(&author);
        !self.refusing().contains_key(&author)
            && self
                .allowance(&author, split, now)
                .is_none_or(|n| self.community.by_author(&author).take(n).any(|r| r.id == record.id))
    }

    /// The lines of the wanted records, up to about `max_bytes`, leaving out
    /// anything this peer does not pass on.
    pub fn lines(&self, wanted: &[RecordId], max_bytes: usize, now: Time) -> Vec<String> {
        let offered: HashSet<_> = self.offered(false, now).into_iter().map(|(_, id)| id).collect();
        let mut left = max_bytes;
        let held = wanted.iter().filter(|id| offered.contains(id)).filter_map(|id| self.community.get(id));
        held.map_while(|r| {
            left = left.checked_sub(r.line.len() + 1)?;
            Some(r.line.clone())
        })
        .collect()
    }

    /// The genesis and the top references, best first: those signed by
    /// accounts the owner follows, then by the most accounts older than a week.
    pub fn card(&self, now: Time) -> CardLines {
        let hidden = self.hidden();
        let mut targets: BTreeMap<RecordId, (bool, usize, &Arc<Record>)> = BTreeMap::new();
        for (record, reference) in self.community.references() {
            let author = record.author();
            if hidden.contains_key(&author) {
                continue;
            }
            let followed = self.settings.followed.contains(&author);
            let first = self.seen.accounts.get(&author).copied().unwrap_or(now);
            let old = usize::from(now.0 - first.0 >= NEW_ACCOUNT_DAYS * DAY);
            let entry = targets.entry(reference.community).or_insert((followed, 0, record));
            if followed && !entry.0 {
                (entry.0, entry.2) = (true, record);
            }
            entry.1 += old;
        }
        let mut ranked: Vec<_> = targets.into_iter().collect();
        ranked.sort_by_key(|(id, (followed, old, _))| (!followed, usize::MAX - old, *id));
        CardLines {
            genesis: self.community.get(&self.community.id).expect("always held").line.clone(),
            references: ranked.into_iter().take(CARD_REFERENCES).map(|(_, (_, _, r))| r.line.clone()).collect(),
        }
    }

    /// Moves every loose record into a new segment file. Returns its name, or
    /// `None` if there is nothing to seal.
    pub fn seal(&mut self, now: Time) -> Result<Option<String>> {
        let folder = self.folder.clone();
        let lock = folder.lock()?;
        self.refresh_locked(&lock, now)?;
        let refusing = self.refusing();
        let loose: Vec<_> = self
            .community
            .records()
            .filter(|r| !self.sealed.contains(&r.id) && !refusing.contains_key(&r.author()))
            .map(|r| &**r)
            .collect();
        if loose.iter().all(|r| r.header.kind == Kind::Genesis) {
            return Ok(None);
        }
        let bytes = segment::seal(loose.into_iter());
        let name = describe(&bytes, String::new())?.file_name();
        self.store_segment(&lock, &name, &bytes, now)?;
        Ok(Some(name))
    }

    /// Checks a downloaded segment and adds it to this copy.
    pub fn adopt(&mut self, info: &SegmentInfo, bytes: &[u8], now: Time) -> Result<usize> {
        let records = segment::verify(bytes, &info.sha256, &self.community)?;
        let name = describe(bytes, info.infohash.clone())?.file_name();
        ensure!(name == info.file_name(), "the manifest gives the wrong dates for this segment");
        let folder = self.folder.clone();
        let lock = folder.lock()?;
        self.store_segment(&lock, &name, bytes, now)?;
        Ok(records.len())
    }

    fn store_segment(&mut self, lock: &Lock, name: &str, bytes: &[u8], now: Time) -> Result<()> {
        self.folder.replace(&format!("segments/{name}"), bytes)?;
        self.refresh_locked(lock, now)?;
        // A crash before this line leaves records in both places, which is harmless.
        let loose: String = self
            .community
            .records()
            .filter(|r| !self.sealed.contains(&r.id) && r.id != self.community.id)
            .map(|r| format!("{}\n", r.line))
            .collect();
        self.folder.replace("recent.jsonl", loose.as_bytes())?;
        self.recent_at = loose.len() as u64;
        Ok(())
    }

    /// Signs a list of the segments held here and saves it for others to fetch.
    pub fn publish_manifest(&self, account: &Account, segments: Vec<SegmentInfo>) -> Result<Manifest> {
        let _lock = self.folder.lock()?;
        let own = self.manifests()?.into_iter().find(|(m, _)| m.publisher == account.id());
        let number = own.map_or(1, |(m, _)| m.number + 1);
        let manifest = Manifest { community: self.community.id, publisher: account.id(), number, segments };
        self.folder.save_manifest(&manifest.publisher, &manifest.clone().sign(account)?)?;
        Ok(manifest)
    }

    pub fn manifests(&self) -> Result<Vec<(Manifest, String)>> {
        let lines = self.folder.manifests()?;
        Ok(lines
            .into_iter()
            .filter_map(|line| Some((Manifest::parse(&line).ok()?, line)))
            .filter(|(m, _)| m.community == self.community.id)
            .collect())
    }
}

/// What a manifest says about a segment file.
pub fn describe(bytes: &[u8], infohash: String) -> Result<SegmentInfo> {
    let text = std::str::from_utf8(bytes)?;
    let time = |line: Option<&str>| -> Result<Time> { Ok(Record::parse(line.context("empty segment")?)?.header.time) };
    Ok(SegmentInfo {
        sha256: torboard_core::id::sha256(bytes),
        infohash,
        bytes: bytes.len() as u64,
        records: text.lines().count() as u64,
        from: time(text.lines().next())?,
        to: time(text.lines().next_back())?,
    })
}

impl CardLines {
    /// Checks a card from another peer. References that do not hold up are
    /// dropped. A wrong genesis fails the whole card.
    pub fn check(&self, id: &RecordId) -> Result<(Genesis, Vec<Link>)> {
        let community = Community::new(&self.genesis)?;
        ensure!(community.id == *id, "the genesis belongs to another community");
        let link = |line: &String| {
            let record = Record::parse(line).ok()?;
            community.check_alone(&record).ok()?;
            match record.body {
                Body::Reference(Reference { community, label, hints, active: true, .. }) => {
                    Some(Link { community, label, hints })
                }
                _ => None,
            }
        };
        Ok((community.genesis.clone(), self.references.iter().take(CARD_REFERENCES).filter_map(link).collect()))
    }
}
