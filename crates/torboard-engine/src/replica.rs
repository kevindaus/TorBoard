//! This computer's copy of one community, and the owner's choices about it.

use crate::segment;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, hash_map::Entry},
    fs, mem,
    ops::Bound::Excluded,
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
/// How many seconds after its arrival a record may still go around live.
const STILL_NEW: i64 = 10 * 60;
/// More than this waits for the usual syncs.
const MAX_UNCONFIRMED: usize = 100;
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
    /// Neither fetch nor share anything for now.
    pub paused: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Seen {
    joined: Option<Time>,
    /// The start of each day on which this peer compared records with another.
    online: BTreeSet<Time>,
}

/// Computers that hold each of this account's records.
type Receipts = HashMap<RecordId, BTreeSet<String>>;
/// Computers counted for one record. More makes no difference to its author.
pub const MAX_RECEIPTS: usize = 100;

/// When a record reached this peer. Unlike the time inside the record, its
/// author cannot choose this one.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Arrival {
    id: RecordId,
    time: Time,
}

#[derive(Debug, Default)]
pub struct Received {
    pub added: Vec<Arc<Record>>,
    /// From accounts on a list the owner follows.
    pub refused: usize,
    pub waiting: usize,
    pub known: Vec<RecordId>,
    /// Broken or forged. The sender should have known better.
    pub bad: Vec<Error>,
}

/// What was in a downloaded segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Adopted {
    pub records: usize,
    /// From accounts on a list the owner follows, and thrown away.
    pub refused: usize,
}

/// How much the owner can write before other computers hold it back.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Allowance {
    pub per_day: usize,
    /// How many more records others would pass on at once.
    pub left: usize,
    /// When the next record would be passed on.
    pub next: Time,
    /// When the account is no longer new.
    pub ends: Time,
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
    arrived: HashMap<RecordId, Time>,
    arrivals_at: u64,
    recent_at: u64,
    /// Each segment file and whose records it holds.
    segments: BTreeMap<String, HashSet<AccountId>>,
    sealed: HashSet<RecordId>,
    /// Records turned down, so that they are not fetched again on every sync.
    skipped: HashSet<RecordId>,
    receipts: Receipts,
    /// Records by other programs that `refresh` has not told about yet.
    noticed: Vec<Arc<Record>>,
}

impl Replica {
    /// Creates a community. Solves the joining puzzle first, and fails if
    /// `cancel` is set before that is done.
    pub fn found(home: &Home, account: &Account, genesis: Genesis, now: Time, cancel: &AtomicBool) -> Result<Self> {
        let record = Community::found(genesis, account, now, cancel)?.context("the puzzle was cancelled")?;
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
            replica.change_seen(|seen| _ = seen.joined.get_or_insert(now))?;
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
            receipts: folder.load("receipts.json")?,
            folder,
            me,
            arrived: HashMap::new(),
            arrivals_at: 0,
            recent_at: 0,
            segments: BTreeMap::new(),
            sealed: HashSet::new(),
            skipped: HashSet::new(),
            noticed: Vec::new(),
        };
        replica.refresh(Time::now())?;
        Ok(replica)
    }

    pub(crate) fn me(&self) -> Option<AccountId> {
        self.me
    }

    pub fn folder(&self) -> &Folder {
        &self.folder
    }

    /// Picks up what other programs using the same folder have changed. Tells
    /// about each of their records once, whatever read it first.
    pub fn refresh(&mut self, now: Time) -> Result<Vec<Arc<Record>>> {
        let folder = self.folder.clone();
        let lock = folder.lock()?;
        self.refresh_locked(&lock, now)?;
        Ok(mem::take(&mut self.noticed))
    }

    fn refresh_locked(&mut self, _: &Lock, now: Time) -> Result<()> {
        let settings = self.folder.load("settings.json")?;
        if self.settings != settings {
            self.settings = settings;
            self.skipped.clear();
        }
        // Read first, so that a record another program stored keeps its time.
        let has_arrivals = self.folder.has("arrivals.jsonl");
        let (lines, at) = self.folder.read_lines("arrivals.jsonl", self.arrivals_at)?;
        self.arrivals_at = at;
        let arrivals = lines.iter().filter_map(|l| serde_json::from_str::<Arrival>(l).ok());
        self.arrived.extend(arrivals.map(|a| (a.id, a.time)));
        let mut added = Vec::new();
        for name in self.folder.segments()? {
            if self.segments.contains_key(&name) {
                continue;
            }
            // Sealing moves records out of recent.jsonl, so read that again too.
            self.recent_at = 0;
            let path = self.folder.segment_path(&name);
            let hash = segment::hash_in_name(&name).with_context(|| format!("{name} has no hash in its name"))?;
            let records = match segment::verify(&fs::read(&path)?, &hash, &self.community) {
                Ok(records) => records,
                Err(error) => {
                    // Set it aside. Sync fetches the records again.
                    tracing::warn!(name, %error, "this history file is damaged");
                    fs::rename(&path, path.with_extension("damaged"))?;
                    continue;
                }
            };
            self.sealed.extend(records.iter().map(|r| r.id));
            self.segments.insert(name, records.iter().map(|r| r.author()).collect());
            added.extend(self.take(records, now).added);
        }
        if self.folder.len_of("recent.jsonl") < self.recent_at {
            self.recent_at = 0;
        }
        let (lines, at) = self.folder.read_lines("recent.jsonl", self.recent_at)?;
        self.recent_at = at;
        // A line damaged on disk is skipped. Sync fetches the record again.
        added.extend(self.take(lines.iter().filter_map(|l| Record::parse(l).ok()), now).added);
        // A folder from before arrivals were kept has only the claimed times.
        self.note_arrivals(&added, |r| if has_arrivals { now } else { r.header.time })?;
        self.noticed.extend(added);
        Ok(())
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
            let id = record.id;
            match self.community.insert(record, now) {
                Ok(Outcome::Added(added)) => received.added.extend(added),
                Ok(Outcome::Waiting(_) | Outcome::Early) => received.waiting += 1,
                Ok(Outcome::Known) => received.known.push(id),
                Err(error) => received.bad.push(error),
            }
        }
        received
    }

    fn keep(&mut self, added: &[Arc<Record>], now: Time) -> Result<()> {
        if !added.is_empty() {
            let lines: Vec<_> = added.iter().map(|r| r.line.as_str()).collect();
            self.recent_at = self.folder.append("recent.jsonl", self.recent_at, &lines)?;
            self.note_arrivals(added, |_| now)?;
        }
        Ok(())
    }

    fn note_arrivals(&mut self, added: &[Arc<Record>], time: impl Fn(&Record) -> Time) -> Result<()> {
        let mut lines = Vec::new();
        for record in added {
            if let Entry::Vacant(entry) = self.arrived.entry(record.id) {
                let time = *entry.insert(time(record));
                lines.push(serde_json::to_string(&Arrival { id: record.id, time })?);
            }
        }
        if !lines.is_empty() {
            let lines: Vec<_> = lines.iter().map(String::as_str).collect();
            self.arrivals_at = self.folder.append("arrivals.jsonl", self.arrivals_at, &lines)?;
        }
        Ok(())
    }

    /// Must be called with the folder locked.
    fn change_seen(&mut self, change: impl FnOnce(&mut Seen)) -> Result<()> {
        self.seen = self.folder.load("seen.json")?;
        change(&mut self.seen);
        Ok(self.folder.save("seen.json", &self.seen)?)
    }

    /// Notes that this peer has compared records with another today. A record
    /// from before today that shows up tomorrow is then known to be late.
    pub fn mark_online(&mut self, now: Time) -> Result<()> {
        if self.seen.online.contains(&now.day()) {
            return Ok(());
        }
        let _lock = self.folder.lock()?;
        self.change_seen(|seen| _ = seen.online.insert(now.day()))
    }

    /// This account's records that others can already get here.
    pub fn own_offered(&self, now: Time) -> Vec<RecordId> {
        let Some(me) = &self.me else { return Vec::new() };
        self.passed_on(me, now).iter().map(|r| r.id).collect()
    }

    /// Notes which of this account's records another computer turned out to hold.
    pub fn confirm(&mut self, peer: &str, held: impl IntoIterator<Item = RecordId>) -> Result<()> {
        let mut changed = false;
        for id in held {
            let peers = self.receipts.entry(id).or_default();
            changed |= peers.len() < MAX_RECEIPTS && peers.insert(peer.to_owned());
        }
        if changed {
            let _lock = self.folder.lock()?;
            self.folder.save("receipts.json", &self.receipts)?;
        }
        Ok(())
    }

    /// Other computers known to hold this record of the owner's. `None` for a
    /// record by someone else.
    pub fn receipts(&self, record: &Record) -> Option<usize> {
        (Some(record.author()) == self.me).then(|| self.receipts.get(&record.id).map_or(0, BTreeSet::len))
    }

    /// Grows with every receipt.
    pub fn all_receipts(&self) -> usize {
        self.receipts.values().map(BTreeSet::len).sum()
    }

    /// Writes a record as this account. Solves the puzzle without holding the
    /// lock, and starts over if the account posted elsewhere meanwhile.
    pub fn write(&mut self, account: &Account, body: Body, now: Time) -> Result<Arc<Record>> {
        let folder = self.folder.clone();
        loop {
            self.refresh_locked(&folder.lock()?, now)?;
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
        // What was turned down before may be welcome now.
        self.skipped.clear();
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

    pub(crate) fn arrival(&self, record: &Record) -> Time {
        let founding = || self.seen.joined.filter(|_| record.header.kind == Kind::Genesis);
        self.arrived.get(&record.id).copied().or_else(founding).unwrap_or(record.header.time)
    }

    /// When this peer first saw an account.
    fn first_seen(&self, account: &AccountId) -> Option<Time> {
        self.community.by_author(account).map(|r| self.arrival(r)).min()
    }

    /// Dated before a whole day on which this peer was online and did not get
    /// it. Either its author was offline, or the date is false.
    fn is_late(&self, record: &Record, arrival: Time) -> bool {
        let (claimed, arrived) = (record.header.time.day(), arrival.day());
        claimed < arrived && self.seen.online.range((Excluded(claimed), Excluded(arrived))).next().is_some()
    }

    /// The part of an account's history that this peer passes on by now.
    ///
    /// A daily number applies to records that arrived while the account was
    /// new, that arrived late, or that arrived within a week after the account
    /// posted more than it paid for. The rest follow at once, but never before
    /// an earlier record, since nobody could check them without it.
    fn passed_on(&self, account: &AccountId, now: Time) -> Vec<&Arc<Record>> {
        let records: Vec<_> = self.community.by_author(account).collect();
        if Some(*account) == self.me {
            return records;
        }
        const WEEK: i64 = NEW_ACCOUNT_DAYS * DAY;
        let first = self.first_seen(account).unwrap_or(now);
        let underpaid = self.community.underpaid_at(account, |r| self.arrival(r));
        let per_day = self.community.genesis.new_account_posts_per_day as usize;
        let mut releases: Vec<i64> = Vec::new();
        let is_released = |record: &&Arc<Record>| {
            let arrival = self.arrival(record);
            // To a peer that has just joined, everyone looks new and all of
            // history looks late.
            let settled = self.seen.joined.is_some_and(|joined| arrival.0 - joined.0 >= WEEK);
            let latest = underpaid.partition_point(|at| *at <= arrival).checked_sub(1).map(|n| underpaid[n]);
            let cheats = latest.is_some_and(|at| arrival.0 - at.0 < WEEK);
            let suspect = cheats || settled && self.is_late(record, arrival);
            let new = settled && arrival.0 - first.0 < WEEK;
            if !suspect && !new {
                return true;
            }
            let turn = match releases.len().checked_sub(per_day) {
                Some(earlier) if per_day > 0 => releases[earlier] + DAY,
                Some(_) => i64::MAX,
                None => arrival.0,
            };
            let release = arrival.0.max(turn).min(if suspect { i64::MAX } else { first.0 + WEEK });
            releases.push(release);
            release <= now.0
        };
        records.into_iter().take_while(is_released).collect()
    }

    /// The daily limit that others put on the owner while the account is new.
    /// They count from when they first saw it, so this is a close guess.
    pub fn allowance(&self, now: Time) -> Option<Allowance> {
        let me = self.me.as_ref()?;
        let ends = self.first_seen(me).unwrap_or(now).0 + NEW_ACCOUNT_DAYS * DAY;
        let per_day = self.community.genesis.new_account_posts_per_day as usize;
        if now.0 >= ends {
            return None;
        }
        let mut releases: Vec<i64> = Vec::new();
        let next = |releases: &[i64], arrival: i64| {
            let turn = releases.len().checked_sub(per_day).and_then(|earlier| releases.get(earlier));
            turn.map_or(arrival, |t| arrival.max(t + DAY)).min(ends)
        };
        for record in self.community.by_author(me) {
            releases.push(next(&releases, self.arrival(record).0));
        }
        let used = releases.iter().filter(|r| **r > now.0 - DAY).count();
        let next = Time(next(&releases, now.0));
        Some(Allowance { per_day, left: per_day.saturating_sub(used), next, ends: Time(ends) })
    }

    /// The records this peer passes on. The rest are kept back, not lost.
    pub fn offered(&self, only_lists: bool, now: Time) -> Vec<(Time, RecordId)> {
        let refusing = self.refusing();
        let accounts = self.community.accounts().filter(|a| !refusing.contains_key(a));
        let records = accounts.flat_map(|a| self.passed_on(a, now));
        records.filter(|r| !only_lists || r.header.kind == Kind::Blocklist).map(|r| r.order()).collect()
    }

    /// Leaves out records already held or turned down.
    pub fn wanted(&self, ids: Vec<RecordId>) -> Vec<RecordId> {
        ids.into_iter().filter(|id| !self.community.knows(id) && !self.skipped.contains(id)).collect()
    }

    /// Whether a line that just arrived live goes on to others. One that a sync
    /// brought moments before does too, because others may depend on this peer
    /// for it.
    pub fn spreads(&self, received: &Received, line: &str, now: Time) -> bool {
        let lately = |r: &&Arc<Record>| now.0 - self.arrival(r).0 < STILL_NEW;
        let known = received.known.iter().filter_map(|id| self.community.get(id)).filter(lately);
        received.added.iter().chain(known).any(|r| r.line == line && self.passes_on(r, now))
    }

    /// This account's records that no other computer is known to hold, oldest
    /// first.
    pub fn unconfirmed(&self) -> Vec<String> {
        let Some(me) = &self.me else { return Vec::new() };
        let own = self.community.by_author(me).filter(|r| r.id != self.community.id && self.receipts(r) == Some(0));
        let newest: Vec<_> = own.rev().take(MAX_UNCONFIRMED).map(|r| r.line.clone()).collect();
        newest.into_iter().rev().collect()
    }

    /// Whether a record that just arrived may be passed on right away.
    pub fn passes_on(&self, record: &Record, now: Time) -> bool {
        let author = record.author();
        !self.refusing().contains_key(&author) && self.passed_on(&author, now).iter().any(|r| r.id == record.id)
    }

    /// The lines of the wanted records, up to about `max_bytes`, leaving out
    /// anything this peer does not pass on.
    pub fn lines(&self, wanted: &[RecordId], max_bytes: usize, now: Time) -> Vec<String> {
        let refusing = self.refusing();
        let held: Vec<_> = wanted.iter().filter_map(|id| self.community.get(id)).collect();
        let authors: HashSet<_> = held.iter().map(|r| r.author()).filter(|a| !refusing.contains_key(a)).collect();
        let offered: HashSet<_> = authors.iter().flat_map(|a| self.passed_on(a, now)).map(|r| r.id).collect();
        let mut left = max_bytes;
        held.into_iter()
            .filter(|r| offered.contains(&r.id))
            .map_while(|r| {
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
            let first = self.first_seen(&author).unwrap_or(now);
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
        let name = segment::describe(&bytes, String::new())?.file_name();
        self.store_segment(&lock, &name, &bytes, now)?;
        Ok(Some(name))
    }

    /// Segment files that may be handed out. One that holds records of a listed
    /// account stays on disk but goes to nobody.
    pub fn shareable(&self) -> Vec<&String> {
        let refusing = self.refusing();
        let allowed = |accounts: &HashSet<AccountId>| !accounts.iter().any(|a| refusing.contains_key(a));
        self.segments.iter().filter(|(_, accounts)| allowed(accounts)).map(|(name, _)| name).collect()
    }

    /// Checks a downloaded segment and adds it to this copy. If it holds
    /// records of listed accounts, only the others are kept, as loose records.
    pub fn adopt(&mut self, info: &SegmentInfo, bytes: &[u8], now: Time) -> Result<Adopted> {
        let records = segment::verify(bytes, &info.sha256, &self.community)?;
        let name = segment::describe(bytes, info.infohash.clone())?.file_name();
        ensure!(name == info.file_name(), "the manifest gives the wrong dates for this segment");
        let folder = self.folder.clone();
        let lock = folder.lock()?;
        self.refresh_locked(&lock, now)?;
        let refusing = self.refusing();
        let total = records.len();
        let (refused, wanted): (Vec<_>, Vec<_>) = records.into_iter().partition(|r| refusing.contains_key(&r.author()));
        if refused.is_empty() {
            self.store_segment(&lock, &name, bytes, now)?;
        } else {
            self.skipped.extend(refused.iter().map(|r| r.id));
            let added = self.take(wanted, now).added;
            self.keep(&added, now)?;
        }
        Ok(Adopted { records: total - refused.len(), refused: refused.len() })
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
