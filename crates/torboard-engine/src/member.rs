//! A running member: answers other members, passes on new records, and keeps
//! every joined community in sync.

use crate::{
    Replica,
    activity::{Event, Log, Syncing, What},
    limit::Limiter,
    release::{Release, Shelf, Signed},
    replica::{Adopted, Allowance, CardLines, Settings},
    sync::{Asker, answer},
};
use anyhow::{Context, Result, bail, ensure};
use futures::StreamExt;
use rand::seq::{IndexedRandom, IteratorRandom};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{Read, Seek, SeekFrom},
    mem,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};
use tokio::{
    sync::{Semaphore, mpsc},
    task::block_in_place,
};
use torboard_core::{
    AccountId, Kind, RecordId, Time,
    discover::{Card, Fetched, Graph, Limits, discover},
    id::hash,
    manifest::{Manifest, SegmentInfo},
    plain,
};
use torboard_net::{Address, Incoming, Network, Peer, Protocol, Sender, Source, Verdict};
use torboard_store::Home;
use torboard_torrent::{Torrents, Wanted};

/// Record IDs in one request.
const MAX_IDS: usize = 1000;
const CHUNK: usize = 1024 * 1024;
/// More than this from one member in one sync is put off to the next.
const MAX_MISSING: usize = 200_000;
/// Far more than two honest members need, however much they differ.
const MAX_ROUNDS: usize = 100;
/// One comparison with one member takes at most this many times the patience.
/// The next one goes on from there.
const LONGEST_SYNC: u32 = 10;
/// Fetching costs the sender more to answer than a small question.
const FETCH_UNITS: u32 = 4;
/// The largest history file, with some room.
const MAX_SEGMENT: u64 = 600 * 1024 * 1024;
/// Peers that filter nothing, which a peer that follows block lists stays
/// connected to.
const UNFILTERED_LINKS: usize = 2;
/// Answers worked out at the same moment, whoever they are for.
const MAX_ANSWERS: usize = 8;
/// Comparing records reads through a whole community, so it costs more than
/// fetching a few of them.
const COMPARE_UNITS: u32 = 10;
/// Members asked whether they got what was just written here.
const MAX_ASKED: usize = 8;
/// When to ask them. The usual syncs ask again later.
const ASK_AFTER: [Duration; 2] = [Duration::from_secs(4), Duration::from_secs(30)];
/// Members asked at the same moment for a new version of TorBoard, and how long
/// they have to answer or to send a piece of it.
const MAX_ASKED_FOR_RELEASE: usize = 16;
const RELEASE_WITHIN: Duration = Duration::from_secs(10);
const PIECE_WITHIN: Duration = Duration::from_secs(60);
const SLOW_PIECE: Duration = Duration::from_secs(5);
/// Members asked for a community's card at the same moment, how long they have,
/// and how much longer once one has answered.
const MAX_CARDS_ASKED: usize = 32;
const CARDS_WITHIN: Duration = Duration::from_secs(12);
const MORE_CARDS_WITHIN: Duration = Duration::from_secs(2);
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CardRequest {
    community: RecordId,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SyncRequest {
    community: RecordId,
    only_lists: bool,
    message: String,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum FetchRequest {
    Records {
        community: RecordId,
        ids: Vec<RecordId>,
    },
    Manifests {
        community: RecordId,
    },
    Segment {
        community: RecordId,
        sha256: RecordId,
        offset: u64,
    },
    /// The newest version of TorBoard that a member knows, if it is newer than
    /// `known`.
    Release {
        known: Option<Version>,
    },
    /// A piece of its installer.
    Installer {
        version: Version,
        platform: String,
        piece: usize,
    },
}

#[derive(Serialize, Deserialize)]
struct ReleaseAnswer {
    release: Option<Signed>,
    /// The member's newest version and the installers it has for that.
    version: Option<Version>,
    installers: Vec<String>,
}

/// Waits between looking for more members to connect to, growing from the first
/// to the second.
const MEET_FIRST: Duration = Duration::from_secs(4);
const MEET_EVERY: Duration = Duration::from_secs(2 * 60);
/// When to compare records after something arrived, and with how many members.
/// Of many records sent at once, one may have missed this peer.
const FOLLOW_UP_AFTER: Duration = Duration::from_secs(20);
const FOLLOW_UP_WITH: usize = 2;
/// How often to send records again that no other member is known to have. The
/// network ignores a repeat within a minute.
const RESEND_EVERY: Duration = Duration::from_secs(90);

#[derive(Debug, Clone)]
pub struct Timing {
    pub sync_every: Duration,
    /// How often to look for changes made by other programs, such as a post
    /// written on the command line.
    pub watch_every: Duration,
    /// How long another member may take without sending anything new.
    pub patience: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            sync_every: Duration::from_secs(10 * 60),
            watch_every: Duration::from_secs(1),
            patience: Duration::from_secs(60),
        }
    }
}

struct Joined {
    replica: Mutex<Replica>,
    links: Mutex<Links>,
    syncing: Mutex<Syncing>,
    /// When the first live record arrived that is not followed up yet.
    heard: Mutex<Option<Instant>>,
    /// Lines written here that still have to be sent out.
    unsent: Mutex<Vec<String>>,
}

#[derive(Default)]
struct Links {
    peers: Vec<Peer>,
    changed: Option<Instant>,
}

/// One community at a glance.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Summary {
    pub id: RecordId,
    pub name: String,
    pub description: String,
    pub topics: usize,
    pub replies: usize,
    /// Grows with every change to what there is to read.
    pub records: usize,
    pub paused: bool,
    /// Grows when another computer turns out to hold something written here.
    pub receipts: usize,
    /// Accounts that the owner does not want to see here.
    pub hidden: usize,
    /// The daily limit, while the owner's account is new here.
    pub allowance: Option<Allowance>,
}

/// One community's copy on this computer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Copy {
    pub id: RecordId,
    pub bytes: u64,
    /// History files offered over BitTorrent.
    pub shared_files: usize,
    pub syncing: Syncing,
}

pub struct Member {
    home: Home,
    me: Option<AccountId>,
    network: Network,
    torrents: Option<Torrents>,
    timing: Timing,
    joined: Mutex<HashMap<RecordId, Arc<Joined>>>,
    limiter: Limiter<Source>,
    answers: Semaphore,
    log: Log,
    /// Communities with something new written here.
    written: mpsc::UnboundedSender<RecordId>,
    to_ask: Mutex<Option<mpsc::UnboundedReceiver<RecordId>>>,
    shelf: OnceLock<Arc<Shelf>>,
}

fn topic(community: &RecordId) -> String {
    format!("torboard/1/{community}")
}

fn members_key(community: &RecordId) -> Vec<u8> {
    hash("torboard/1/members", &community.0).to_vec()
}

fn unfiltered_key(community: &RecordId) -> Vec<u8> {
    hash("torboard/1/unfiltered", &community.0).to_vec()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // A panic elsewhere must not stop every other community.
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

impl Joined {
    fn is_paused(&self) -> bool {
        self.with(|r| r.settings.paused)
    }

    fn with<T>(&self, work: impl FnOnce(&mut Replica) -> T) -> T {
        block_in_place(|| work(&mut lock(&self.replica)))
    }
}

impl Member {
    pub fn new(
        home: Home,
        me: Option<AccountId>,
        network: Network,
        torrents: Option<Torrents>,
        timing: Timing,
    ) -> Self {
        let (written, to_ask) = mpsc::unbounded_channel();
        Self {
            home,
            me,
            network,
            torrents,
            timing,
            joined: Mutex::default(),
            limiter: Limiter::default(),
            answers: Semaphore::new(MAX_ANSWERS),
            log: Log::default(),
            written,
            to_ask: Mutex::new(Some(to_ask)),
            shelf: OnceLock::new(),
        }
    }

    pub fn network(&self) -> &Network {
        &self.network
    }

    /// Takes part in passing on new versions of TorBoard.
    pub fn pass_on_releases(&self, shelf: Arc<Shelf>) {
        _ = self.shelf.set(shelf);
    }

    pub fn torrents(&self) -> Option<&Torrents> {
        self.torrents.as_ref()
    }

    /// What this computer holds, sorted by name.
    pub fn communities(&self) -> Vec<Summary> {
        let summary = |(id, joined): (RecordId, Arc<Joined>)| {
            joined.with(|r| Summary {
                id,
                name: plain(&r.community.genesis.name),
                description: r.community.genesis.description.clone(),
                topics: r.community.count(Kind::Topic),
                replies: r.community.count(Kind::Post),
                records: r.community.len(),
                paused: r.settings.paused,
                receipts: r.all_receipts(),
                hidden: r.hidden().len(),
                allowance: r.allowance(Time::now()),
            })
        };
        let mut found: Vec<_> = self.all_joined().into_iter().map(summary).collect();
        found.sort_by_cached_key(|s| (s.name.to_lowercase(), s.id));
        found
    }

    /// The size and state of every copy on this computer.
    pub fn copies(&self) -> Vec<Copy> {
        let copy = |(id, joined): (RecordId, Arc<Joined>)| {
            let (bytes, shared_files) = joined.with(|r| (r.folder().size(), r.shareable().len()));
            let shared_files = if self.torrents.is_some() { shared_files } else { 0 };
            Copy { id, bytes, shared_files, syncing: *lock(&joined.syncing) }
        };
        self.all_joined().into_iter().map(copy).collect()
    }

    /// What happened since the program started, the newest first.
    pub fn events(&self) -> Vec<Event> {
        self.log.events()
    }

    /// Stops or resumes fetching and sharing one community.
    pub fn pause(&self, community: &RecordId, paused: bool) -> Result<()> {
        self.choose(community, |s| s.paused = paused)
    }

    /// Changes the owner's choices about one community.
    pub fn choose(&self, community: &RecordId, change: impl FnOnce(&mut Settings)) -> Result<()> {
        self.joined(community).context("not a member")?.with(|r| r.change_settings(change))
    }

    /// Looks something up in one community. Works without a connection.
    pub fn read<T>(&self, community: &RecordId, look: impl FnOnce(&Replica) -> T) -> Result<T> {
        Ok(self.joined(community).context("not a member")?.with(|r| look(r)))
    }

    /// Goes offline for good. What is stored can still be read.
    pub async fn stop(&self) {
        self.network.stop().await;
        if let Some(torrents) = &self.torrents {
            torrents.stop().await;
        }
    }

    /// Runs until the network stops.
    pub async fn run(self: Arc<Self>, mut incoming: mpsc::Receiver<Incoming>) {
        let member = self.clone();
        let watching = tokio::spawn(async move { member.watch().await });
        let member = self.clone();
        let syncing = tokio::spawn(async move { member.keep_syncing().await });
        let member = self.clone();
        let asking = tokio::spawn(async move { member.ask_for_receipts().await });
        let member = self.clone();
        let meeting = tokio::spawn(async move { member.meet_others().await });
        let member = self.clone();
        let resending = tokio::spawn(async move { member.resend().await });
        let member = self.clone();
        let following = tokio::spawn(async move { member.follow_up().await });
        while let Some(event) = incoming.recv().await {
            let member = self.clone();
            tokio::spawn(async move {
                if let Err(error) = member.handle(event).await {
                    tracing::debug!(%error, "could not handle a message");
                }
            });
        }
        watching.abort();
        syncing.abort();
        asking.abort();
        meeting.abort();
        resending.abort();
        following.abort();
    }

    fn joined(&self, community: &RecordId) -> Option<Arc<Joined>> {
        lock(&self.joined).get(community).cloned()
    }

    /// A community that others may ask about.
    fn open(&self, community: &RecordId) -> Result<Arc<Joined>> {
        self.joined(community).filter(|j| !j.is_paused()).context("not a member")
    }

    fn all_open(&self) -> Vec<(RecordId, Arc<Joined>)> {
        self.all_joined().into_iter().filter(|(_, joined)| !joined.is_paused()).collect()
    }

    fn all_joined(&self) -> Vec<(RecordId, Arc<Joined>)> {
        lock(&self.joined).iter().map(|(id, joined)| (*id, joined.clone())).collect()
    }

    /// Notices new communities and records made by other programs, and sends
    /// the records out.
    async fn watch(&self) {
        let mut advertised = HashMap::new();
        let mut shared = HashMap::new();
        loop {
            if let Err(error) = self.watch_once(&mut advertised).await {
                tracing::warn!(%error, "could not read the community folders");
            }
            if let Err(error) = self.share_segments(&mut shared).await {
                tracing::warn!(%error, "could not share history");
            }
            tokio::time::sleep(self.timing.watch_every).await;
        }
    }

    /// Opens every community in the folder. `run` keeps doing this by itself.
    pub async fn load(&self) -> Result<()> {
        self.watch_once(&mut HashMap::new()).await
    }

    async fn watch_once(&self, advertised: &mut HashMap<RecordId, bool>) -> Result<()> {
        for id in self.home.communities()? {
            if self.joined(&id).is_none() {
                let replica = block_in_place(|| Replica::open(&self.home, &id, self.me))?;
                tracing::info!(community = %id, records = replica.community.len(), "opened");
                let joined = Joined {
                    // Written while offline, perhaps.
                    unsent: Mutex::new(replica.unconfirmed()),
                    replica: Mutex::new(replica),
                    links: Mutex::default(),
                    heard: Mutex::default(),
                    syncing: Mutex::default(),
                };
                lock(&self.joined).insert(id, Arc::new(joined));
                self.network.join(topic(&id)).await;
                self.network.advertise(members_key(&id)).await;
            }
        }
        for (id, joined) in self.all_open() {
            let unsent = mem::take(&mut *lock(&joined.unsent));
            for line in unsent {
                self.send(&id, &joined, line).await;
            }
        }
        for (id, joined) in self.all_joined() {
            let (lines, unfiltered) = joined.with(|replica| -> Result<_> {
                let now = Time::now();
                let added = replica.refresh(now)?;
                let sharing = !replica.settings.paused;
                let lines = added.iter().filter(|r| sharing && replica.passes_on(r, now)).map(|r| r.line.clone());
                Ok((lines.collect::<Vec<_>>(), replica.is_unfiltered()))
            })?;
            let records = lines.len();
            let mut all_sent = true;
            for line in lines {
                let sent = self.send(&id, &joined, line).await;
                tracing::info!(community = %id, sent, "new record from this computer");
                all_sent &= sent;
            }
            if records > 0 {
                _ = self.written.send(id);
                self.log.note(What::Written { community: id, records, sent: all_sent }, Time::now());
            }
            if advertised.insert(id, unfiltered) != Some(unfiltered) {
                let key = unfiltered_key(&id);
                if unfiltered { self.network.advertise(key).await } else { self.network.withdraw(key).await }
            }
        }
        Ok(())
    }

    /// Sends a line to connected members, or keeps it for later if there are none.
    async fn send(&self, id: &RecordId, joined: &Joined, line: String) -> bool {
        let sent = self.network.publish(topic(id), line.clone().into_bytes()).await;
        if !sent {
            lock(&joined.unsent).push(line);
        }
        sent
    }

    /// Stays connected to several members of each community, so that no single
    /// one of them is needed.
    async fn meet_others(&self) {
        let mut wait = MEET_FIRST;
        loop {
            tokio::time::sleep(wait.mul_f64(rand::random_range(0.75..1.25))).await;
            self.meet().await;
            wait = (wait * 2).min(MEET_EVERY);
        }
    }

    async fn meet(&self) {
        for (id, _) in self.all_open() {
            self.network.meet(topic(&id), members_key(&id)).await;
        }
    }

    async fn follow_up(&self) {
        loop {
            tokio::time::sleep(Duration::from_secs(5).mul_f64(rand::random_range(0.75..1.25))).await;
            for (id, joined) in self.all_open() {
                if lock(&joined.heard).take_if(|t| t.elapsed() >= FOLLOW_UP_AFTER).is_none() {
                    continue;
                }
                let peers: HashSet<_> = self.network.connections().await.into_iter().map(|c| c.peer).collect();
                let chosen = peers.into_iter().choose_multiple(&mut rand::rng(), FOLLOW_UP_WITH);
                self.sync_with(&id, chosen).await;
            }
        }
    }

    /// Sends again what got lost, such as on a connection that just broke.
    async fn resend(&self) {
        let mut before: HashSet<String> = HashSet::new();
        loop {
            tokio::time::sleep(RESEND_EVERY).await;
            let mut now = HashSet::new();
            for (id, joined) in self.all_open() {
                let lines = joined.with(|r| r.unconfirmed());
                let waiting: HashSet<_> = lock(&joined.unsent).iter().cloned().collect();
                let mut resent = false;
                for line in lines.iter().filter(|l| before.contains(*l) && !waiting.contains(*l)) {
                    resent |= self.send(&id, &joined, line.clone()).await;
                }
                if resent {
                    _ = self.written.send(id);
                }
                now.extend(lines);
            }
            before = now;
        }
    }

    async fn keep_syncing(&self) {
        loop {
            // Spread out, so that members do not all sync at the same moment.
            let wait = self.timing.sync_every.mul_f64(rand::random_range(0.75..1.25));
            tokio::time::sleep(wait).await;
            self.ask_for_release(1).await;
            for (id, joined) in self.all_open() {
                self.sync_with(&id, self.partners(&id, &joined).await).await;
            }
        }
    }

    /// Compares records with connected members soon after something was written
    /// here, so that its author sees it arrive.
    async fn ask_for_receipts(&self) {
        let Some(mut to_ask) = lock(&self.to_ask).take() else { return };
        while let Some(id) = to_ask.recv().await {
            for wait in ASK_AFTER {
                tokio::time::sleep(wait).await;
                let connected: HashSet<_> = self.network.connections().await.into_iter().map(|c| c.peer).collect();
                self.sync_with(&id, connected.into_iter().take(MAX_ASKED)).await;
            }
        }
    }

    /// Two random members, one of them already connected, plus the unfiltered
    /// links if this peer filters.
    async fn partners(&self, id: &RecordId, joined: &Joined) -> HashSet<Peer> {
        let mut members: HashSet<_> = self.network.find(members_key(id)).await.into_iter().collect();
        let connected: HashSet<_> = self.network.connections().await.into_iter().map(|c| c.peer).collect();
        // Anybody can be listed as a member, so do not count on the first alone.
        let mut partners: HashSet<_> = connected.iter().copied().choose(&mut rand::rng()).into_iter().collect();
        members.extend(connected);
        partners.extend(members.into_iter().choose(&mut rand::rng()));
        if joined.with(|r| r.is_unfiltered()) {
            return partners;
        }
        let open = self.network.find(unfiltered_key(id)).await;
        let mut links = lock(&joined.links);
        // Some may only claim to be unfiltered, so one is replaced every day.
        if links.changed.is_none_or(|t| t.elapsed() > DAY) {
            links.changed = Some(Instant::now());
            if !links.peers.is_empty() {
                links.peers.remove(0);
            }
        }
        links.peers.retain(|p| open.contains(p));
        let fresh: Vec<_> = open.into_iter().filter(|p| !links.peers.contains(p)).collect();
        let room = UNFILTERED_LINKS - links.peers.len();
        links.peers.extend(fresh.choose_multiple(&mut rand::rng(), room));
        partners.extend(&links.peers);
        partners
    }

    /// Waits for the sender's turn. Fails if it has asked for far too much.
    async fn admit(&self, from: Sender, units: u32) -> Result<()> {
        let wait = self.limiter.charge(from.source(), units, Instant::now());
        tokio::time::sleep(wait.with_context(|| format!("{} asks for too much", from.peer))?).await;
        Ok(())
    }

    async fn handle(&self, event: Incoming) -> Result<()> {
        match event {
            Incoming::Connected(from) => {
                let peer = from.peer;
                // Reconnecting over and over makes this peer do work too.
                self.admit(from, COMPARE_UNITS).await?;
                // Let both sides finish introducing themselves.
                tokio::time::sleep(Duration::from_millis(500)).await;
                self.log.note(What::Connected, Time::now());
                for (id, _) in self.all_open() {
                    // Fails when the peer is not a member of this community.
                    if let Err(error) = self.sync(&id, peer).await {
                        tracing::debug!(%peer, %error, "no first sync");
                    }
                }
                self.ask_release(peer).await;
                // The new one may know more members.
                self.meet().await;
            }
            Incoming::Direct(_) => {}
            Incoming::Message { from, topic: name, bytes, verdict } => {
                // Whatever is turned away here still arrives with the next sync.
                self.admit(from, 1).await?;
                _ = verdict.send(self.message(&name, &bytes));
            }
            Incoming::Request { from, protocol, bytes, reply } => {
                let units = match protocol {
                    Protocol::Card => 1,
                    Protocol::Sync => COMPARE_UNITS,
                    Protocol::Fetch => FETCH_UNITS,
                };
                self.admit(from, units).await?;
                let _turn = self.answers.acquire().await?;
                let answer = match protocol {
                    Protocol::Card => self.answer_card(&bytes),
                    Protocol::Sync => self.answer_sync(&bytes),
                    Protocol::Fetch => self.answer_fetch(&bytes),
                }?;
                _ = reply.send(answer);
            }
        }
        Ok(())
    }

    /// A record that arrived live.
    fn message(&self, name: &str, bytes: &[u8]) -> Verdict {
        let Some((community, joined)) = self.all_open().into_iter().find(|(id, _)| topic(id) == name) else {
            return Verdict::Ignore;
        };
        let Ok(line) = std::str::from_utf8(bytes) else { return Verdict::Reject };
        joined.with(|replica| {
            let now = Time::now();
            match replica.receive(&[line.to_owned()], now) {
                Ok(received) if !received.bad.is_empty() => Verdict::Reject,
                Ok(received) if replica.spreads(&received, line, now) => {
                    tracing::info!("new record, passed on");
                    if !received.added.is_empty() {
                        lock(&joined.heard).get_or_insert_with(Instant::now);
                        self.log.note(What::Arrived { community, records: received.added.len() }, now);
                    }
                    Verdict::Accept
                }
                Ok(_) => Verdict::Ignore,
                Err(error) => {
                    tracing::warn!(%error, "could not store a record");
                    Verdict::Ignore
                }
            }
        })
    }

    fn answer_card(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let request: CardRequest = serde_json::from_slice(bytes)?;
        let joined = self.open(&request.community)?;
        Ok(serde_json::to_vec(&joined.with(|r| r.card(Time::now())))?)
    }

    fn answer_sync(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        let request: SyncRequest = serde_json::from_slice(bytes)?;
        let joined = self.open(&request.community)?;
        let question = hex::decode(request.message)?;
        joined.with(|r| answer(&r.offered(request.only_lists, Time::now()), &question))
    }

    fn answer_fetch(&self, bytes: &[u8]) -> Result<Vec<u8>> {
        match serde_json::from_slice(bytes)? {
            FetchRequest::Records { community, ids } => {
                ensure!(ids.len() <= MAX_IDS, "too many records in one request");
                let joined = self.open(&community)?;
                Ok(joined.with(|r| r.lines(&ids, CHUNK, Time::now())).join("\n").into_bytes())
            }
            FetchRequest::Manifests { community } => {
                let joined = self.open(&community)?;
                let mut size = 0;
                let manifests = joined.with(|r| r.manifests())?.into_iter().map(|(_, line)| line);
                let lines: Vec<_> = manifests
                    .take_while(|line| {
                        size += line.len() + 1;
                        size <= CHUNK
                    })
                    .collect();
                Ok(lines.join("\n").into_bytes())
            }
            FetchRequest::Release { known } => {
                let shelf = self.shelf.get().context("passes on no releases")?;
                let newest = shelf.newest();
                let answer = ReleaseAnswer {
                    version: newest.as_ref().map(|r| r.version.clone()),
                    installers: shelf.packages(),
                    release: newest.filter(|r| known.is_none_or(|k| r.version > k)).map(|r| r.signed.clone()),
                };
                Ok(serde_json::to_vec(&answer)?)
            }
            FetchRequest::Installer { version, platform, piece } => {
                let shelf = self.shelf.get().context("passes on no releases")?;
                block_in_place(|| shelf.piece(&version, &platform, piece))
            }
            FetchRequest::Segment { community, sha256, offset } => {
                let joined = self.open(&community)?;
                let path = joined.with(|r| -> Result<_> {
                    let name = r.shareable().into_iter().find(|n| n.ends_with(&format!("_{sha256}.jsonl")));
                    Ok(r.folder().segment_path(name.context("no such segment here")?))
                })?;
                block_in_place(|| {
                    let mut file = File::open(path)?;
                    file.seek(SeekFrom::Start(offset))?;
                    let mut chunk = Vec::new();
                    file.take(CHUNK as u64).read_to_end(&mut chunk)?;
                    Ok(chunk)
                })
            }
        }
    }

    /// Asks several members at once, so that a slow one does not hold up the
    /// rest.
    async fn sync_with(&self, community: &RecordId, peers: impl IntoIterator<Item = Peer>) {
        let all = peers.into_iter().map(|peer| async move {
            // Fails when the peer is not a member of this community.
            if let Err(error) = self.sync(community, peer).await {
                tracing::debug!(%peer, %error, "nothing to compare");
            }
        });
        futures::future::join_all(all).await;
    }

    /// Fetches everything this peer lacks from one member. Block lists come
    /// first, so that unwanted posts are never fetched.
    pub async fn sync(&self, community: &RecordId, peer: Peer) -> Result<usize> {
        let joined = self.open(community)?;
        let whole =
            tokio::time::timeout(self.timing.patience * LONGEST_SYNC, self.fetch_missing(community, peer, &joined));
        let result = whole.await.unwrap_or_else(|_| bail!("{peer} takes too long"));
        let now = Time::now();
        {
            let mut syncing = lock(&joined.syncing);
            syncing.progress = None;
            if result.is_ok() {
                syncing.last = Some(now);
            }
        }
        if let Ok(records @ 1..) = result {
            tracing::info!(%peer, added = records, "synced");
            self.log.note(What::Synced { community: *community, records }, now);
        }
        result
    }

    async fn fetch_missing(&self, community: &RecordId, peer: Peer, joined: &Joined) -> Result<usize> {
        let mut added = 0;
        for only_lists in [true, false] {
            // Moves on with every new record. Without it, a member could claim
            // to have countless records and answer slowly with nothing.
            let mut deadline = tokio::time::Instant::now() + self.timing.patience;
            let ask = async |protocol, bytes, deadline| {
                let answer = tokio::time::timeout_at(deadline, self.network.request(peer, protocol, bytes)).await;
                answer.with_context(|| format!("{peer} keeps this computer waiting"))?
            };
            let (started, own) = joined.with(|r| {
                let now = Time::now();
                (Asker::start(&r.offered(only_lists, now)), r.own_offered(now))
            });
            let (mut asker, first) = started?;
            let mut question = Some(first);
            let mut compared = true;
            let mut rounds = 0;
            while let Some(message) = question {
                rounds += 1;
                ensure!(rounds <= MAX_ROUNDS, "{peer} never finishes comparing");
                let request = SyncRequest { community: *community, only_lists, message: hex::encode(message) };
                let answer = ask(Protocol::Sync, serde_json::to_vec(&request)?, deadline).await?;
                question = block_in_place(|| asker.next(&answer))?;
                if asker.missing.len() > MAX_MISSING {
                    compared = false;
                    break;
                }
            }
            if compared && !only_lists {
                let held = own.into_iter().filter(|id| !asker.lacking.contains(id));
                joined.with(|r| r.confirm(&peer.to_string(), held))?;
            }
            let mut missing = joined.with(|r| r.wanted(asker.missing));
            let wanted = missing.len();
            while !missing.is_empty() {
                lock(&joined.syncing).progress = Some((wanted - missing.len(), wanted));
                let ids: Vec<_> = missing.iter().take(MAX_IDS).copied().collect();
                let request = FetchRequest::Records { community: *community, ids: ids.clone() };
                let bytes = ask(Protocol::Fetch, serde_json::to_vec(&request)?, deadline).await?;
                let lines: Vec<_> = String::from_utf8(bytes)?.lines().map(str::to_owned).collect();
                if lines.is_empty() {
                    missing.drain(..ids.len());
                    continue;
                }
                let received = joined.with(|r| r.receive(&lines, Time::now()))?;
                added += received.added.len();
                if !received.added.is_empty() {
                    deadline = tokio::time::Instant::now() + self.timing.patience;
                }
                if let Some(error) = received.bad.first() {
                    bail!("{peer} sent a bad record: {error}");
                }
                // Answers are cut by size, so ask again for whatever was left out.
                let before = missing.len();
                missing = joined.with(|r| r.wanted(missing));
                if missing.len() == before {
                    missing.drain(..ids.len());
                }
            }
        }
        joined.with(|r| r.mark_online(Time::now()))?;
        Ok(added)
    }

    /// Asks one member for a newer version of TorBoard. Returns the version it
    /// has installers of, and for which platforms.
    async fn ask_release(&self, peer: Peer) -> Option<(Version, Vec<String>)> {
        let shelf = self.shelf.get()?;
        let asked = async {
            let request = FetchRequest::Release { known: shelf.newest().map(|r| r.version.clone()) };
            let asked = self.network.request(peer, Protocol::Fetch, serde_json::to_vec(&request)?);
            let answer: ReleaseAnswer = serde_json::from_slice(&tokio::time::timeout(RELEASE_WITHIN, asked).await??)?;
            if let Some(signed) = answer.release {
                block_in_place(|| shelf.offer(signed))?;
            }
            anyhow::Ok(answer.version.map(|version| (version, answer.installers)))
        };
        asked.await.inspect_err(|error| tracing::debug!(%peer, %error, "no news of a release")).ok().flatten()
    }

    /// Asks connected members for a newer version of TorBoard. Returns who has
    /// installers of which version, and for which platforms.
    pub async fn ask_for_release(&self, members: usize) -> Vec<(Peer, Version, Vec<String>)> {
        let peers: HashSet<_> = self.network.connections().await.into_iter().map(|c| c.peer).collect();
        let chosen = peers.into_iter().choose_multiple(&mut rand::rng(), members.min(MAX_ASKED_FOR_RELEASE));
        let asked = chosen.into_iter().map(|peer| async move {
            let (version, installers) = self.ask_release(peer).await?;
            Some((peer, version, installers))
        });
        futures::future::join_all(asked).await.into_iter().flatten().collect()
    }

    /// Downloads an installer from connected members. A piece that is wrong or
    /// does not come is asked from the next one.
    pub async fn fetch_installer(&self, release: &Release, platform: &str) -> Result<Vec<u8>> {
        let package = release.package(platform)?;
        let has = |(peer, version, installers): (Peer, Version, Vec<String>)| {
            (version == release.version && installers.iter().any(|p| p == platform)).then_some(peer)
        };
        let mut holders: Vec<_> = self.ask_for_release(usize::MAX).await.into_iter().filter_map(has).collect();
        let mut bytes = Vec::new();
        for piece in 0..package.pieces.len() {
            loop {
                let peer = *holders.last().context(
                    "No connected member has the installer right now. Keep TorBoard open and try again later.",
                )?;
                let started = Instant::now();
                let version = release.version.clone();
                let request = FetchRequest::Installer { version, platform: platform.to_owned(), piece };
                let asked = self.network.request(peer, Protocol::Fetch, serde_json::to_vec(&request)?);
                let answer = tokio::time::timeout(PIECE_WITHIN, asked).await.context("too slow").flatten();
                match answer.and_then(|a| package.check(piece, &a).map(|()| a)) {
                    Ok(answer) => {
                        bytes.extend(answer);
                        // The others may be faster.
                        if started.elapsed() > SLOW_PIECE {
                            holders.rotate_right(1);
                        }
                        break;
                    }
                    Err(error) => {
                        tracing::warn!(%peer, %error, "could not get the installer from this member");
                        holders.pop();
                    }
                }
            }
        }
        Ok(bytes)
    }

    /// Members of a community: those at the given addresses, then those found
    /// by looking it up.
    async fn members(&self, community: &RecordId, hints: &[Address]) -> Vec<Peer> {
        let mut members = Vec::new();
        for address in hints.iter().take(8) {
            match self.network.dial(address.clone()).await {
                Ok(()) => {}
                Err(error) => tracing::debug!(%address, %error, "hint did not answer"),
            }
        }
        for connection in self.network.connections().await {
            if hints.iter().any(|h| h.to_string().contains(&connection.peer.to_string()) || *h == connection.address) {
                members.push(connection.peer);
            }
        }
        members.extend(self.network.find(members_key(community)).await);
        members.extend(self.network.connections().await.into_iter().map(|c| c.peer));
        let mut seen = HashSet::new();
        members.retain(|p| seen.insert(*p));
        members
    }

    async fn ask_card(&self, community: &RecordId, peer: Peer) -> Result<CardLines> {
        let request = serde_json::to_vec(&CardRequest { community: *community })?;
        Ok(serde_json::from_slice(&self.network.request(peer, Protocol::Card, request).await?)?)
    }

    /// The cards of up to three members, because one could leave things out,
    /// and whether anybody sent a wrong one. Asks many at once: whoever is
    /// listed as a member may be nothing of the kind, and never answer.
    async fn cards(&self, community: &RecordId, members: Vec<Peer>) -> (Vec<(Peer, CardLines)>, bool) {
        let (mut cards, mut wrong) = (Vec::new(), false);
        let asked = members.into_iter().map(|peer| async move { (peer, self.ask_card(community, peer).await) });
        let mut answers = futures::stream::iter(asked).buffer_unordered(MAX_CARDS_ASKED);
        let mut deadline = tokio::time::Instant::now() + CARDS_WITHIN;
        while cards.len() < 3
            && let Ok(Some((peer, card))) = tokio::time::timeout_at(deadline, answers.next()).await
        {
            let Ok(card) = card else { continue };
            if let Err(error) = block_in_place(|| card.check(community)) {
                tracing::warn!(%peer, %error, "sent a wrong founding record");
                wrong = true;
                continue;
            }
            if cards.is_empty() {
                deadline = deadline.min(tokio::time::Instant::now() + MORE_CARDS_WITHIN);
            }
            cards.push((peer, card));
        }
        (cards, wrong)
    }

    /// Joins a community, trying the given addresses first, and fetches its
    /// recent records.
    pub async fn join(&self, community: &RecordId, hints: &[Address]) -> Result<usize> {
        let members = self.members(community, hints).await;
        ensure!(!members.is_empty(), "found nobody to ask");
        let (cards, _) = self.cards(community, members).await;
        let (_, card) = cards.first().context("nobody who answered is a member of this community")?;
        block_in_place(|| Replica::join(&self.home, &card.genesis, self.me, Time::now()))?;
        self.load().await?;
        let mut added = 0;
        // One member could be hiding something, so ask all of them.
        for (peer, _) in &cards {
            added += self.sync(community, *peer).await.unwrap_or(0);
        }
        Ok(added)
    }

    /// Follows references from community to community. Joins none of them.
    pub async fn discover(self: &Arc<Self>, starts: Vec<RecordId>, hints: Vec<Address>, limits: Limits) -> Graph {
        discover(starts, limits, 8, |id, link_hints| {
            let member = self.clone();
            let mut addresses: Vec<Address> = link_hints.iter().filter_map(|h| h.parse().ok()).collect();
            addresses.extend(hints.clone());
            async move { member.card(&id, &addresses).await }
        })
        .await
    }

    /// The links in the communities on this computer. Asks nobody, so linked
    /// communities that are not here count as unreachable.
    pub async fn own_links(&self) -> Graph {
        let joined = self.all_joined();
        let limits = Limits { max_depth: 1, max_communities: usize::MAX, ..Default::default() };
        discover(joined.iter().map(|(id, _)| *id), limits, 1, |id, _| {
            let card = self.joined(&id).and_then(|j| j.with(|r| r.card(Time::now())).check(&id).ok());
            std::future::ready(match card {
                Some((genesis, references)) => Fetched::Card(Card { genesis, references }),
                None => Fetched::Unreachable,
            })
        })
        .await
    }

    async fn card(&self, id: &RecordId, hints: &[Address]) -> Fetched {
        let own = self.joined(id).map(|j| j.with(|r| r.card(Time::now())));
        // Looking for members can itself take long.
        let asked = tokio::time::timeout(Duration::from_secs(20), async {
            self.cards(id, self.members(id, hints).await).await
        });
        let (others, wrong) = asked.await.unwrap_or_default();
        let cards: Vec<_> = own.into_iter().chain(others.into_iter().map(|(_, card)| card)).collect();
        let mut merged: Option<Card> = None;
        for (genesis, references) in cards.iter().filter_map(|c| block_in_place(|| c.check(id)).ok()) {
            let card = merged.get_or_insert(Card { genesis, references: Vec::new() });
            for link in references {
                if !card.references.iter().any(|l| l.community == link.community) {
                    card.references.push(link);
                }
            }
        }
        match merged {
            Some(card) => Fetched::Card(card),
            None if wrong => Fetched::Invalid,
            None => Fetched::Unreachable,
        }
    }

    /// Offers history files over BitTorrent as they appear, and stops offering
    /// those that turn out to hold records of listed accounts. `shared` maps
    /// each file on offer to its infohash.
    async fn share_segments(&self, shared: &mut HashMap<(RecordId, String), String>) -> Result<()> {
        let Some(torrents) = &self.torrents else { return Ok(()) };
        let mut wanted = HashSet::new();
        for (id, joined) in self.all_open() {
            wanted
                .extend(joined.with(|r| r.shareable().into_iter().map(|name| (id, name.clone())).collect::<Vec<_>>()));
        }
        for file in &wanted {
            if !shared.contains_key(file) {
                let infohash = torrents.share(&self.home.folder(&file.0).segment_path(&file.1)).await?;
                tracing::info!(%infohash, "sharing a history file");
                self.log.note(What::Sharing { community: file.0 }, Time::now());
                shared.insert(file.clone(), infohash);
            }
        }
        let unwanted: Vec<_> = shared.keys().filter(|file| !wanted.contains(file)).cloned().collect();
        for file in unwanted {
            let infohash = &shared[&file];
            torrents.unshare(infohash).await?;
            tracing::info!(%infohash, "no longer sharing a history file");
            shared.remove(&file);
        }
        Ok(())
    }

    /// Asks members which segments exist.
    pub async fn manifests(&self, community: &RecordId, hints: &[Address]) -> Result<Vec<(Peer, Manifest)>> {
        let request = serde_json::to_vec(&FetchRequest::Manifests { community: *community })?;
        let mut found = Vec::new();
        for peer in self.members(community, hints).await.into_iter().take(8) {
            let Ok(bytes) = self.network.request(peer, Protocol::Fetch, request.clone()).await else { continue };
            for line in String::from_utf8_lossy(&bytes).lines() {
                match Manifest::parse(line) {
                    Ok(manifest) if manifest.community == *community => found.push((peer, manifest)),
                    _ => tracing::warn!(%peer, "sent a bad manifest"),
                }
            }
        }
        // The one covering the most history comes first.
        found.sort_by_key(|(_, m)| std::cmp::Reverse(m.segments.iter().map(|s| s.records).sum::<u64>()));
        Ok(found)
    }

    /// Downloads one segment over BitTorrent, checks it and stores it.
    /// `peers` are tried before the wider network.
    pub async fn fetch_by_torrent(
        &self,
        community: &RecordId,
        info: &SegmentInfo,
        peers: Vec<SocketAddr>,
        limit: Duration,
    ) -> Result<Adopted> {
        let torrents = self.torrents.as_ref().context("BitTorrent is switched off")?;
        ensure!(info.bytes <= MAX_SEGMENT, "the history file is too large");
        let name = info.file_name();
        let wanted = Wanted { infohash: &info.infohash, name: &name, bytes: info.bytes };
        let path = torrents.fetch(wanted, peers, limit).await?;
        let stored = self.store_segment(community, info, &std::fs::read(path)?);
        torrents.forget(&info.infohash).await?;
        stored
    }

    /// Downloads one segment from a member over the same connection as posts.
    /// Works when BitTorrent is blocked or both sides are behind routers.
    pub async fn fetch_directly(&self, community: &RecordId, info: &SegmentInfo, peer: Peer) -> Result<Adopted> {
        ensure!(info.bytes <= MAX_SEGMENT, "the history file is too large");
        let mut bytes = Vec::new();
        while (bytes.len() as u64) < info.bytes {
            let offset = bytes.len() as u64;
            let request = FetchRequest::Segment { community: *community, sha256: info.sha256, offset };
            let chunk = self.network.request(peer, Protocol::Fetch, serde_json::to_vec(&request)?).await?;
            ensure!(!chunk.is_empty(), "the segment ended early");
            bytes.extend(chunk);
        }
        self.store_segment(community, info, &bytes)
    }

    fn store_segment(&self, community: &RecordId, info: &SegmentInfo, bytes: &[u8]) -> Result<Adopted> {
        let joined = self.joined(community).context("not a member")?;
        joined.with(|r| r.adopt(info, bytes, Time::now()))
    }

    /// Finds a first peer through the public BitTorrent network, and keeps
    /// this one listed there if `announce` gives a port others can reach.
    pub async fn enter(&self, announce: Option<u16>) {
        let Some(found) = self.torrents.as_ref().and_then(|t| t.entry_points(announce)) else { return };
        found
            .for_each_concurrent(8, |address| async move {
                if let Err(error) = self.network.dial(torboard_net::address_of(address)).await {
                    tracing::debug!(%address, %error, "entry point did not answer");
                }
            })
            .await;
    }
}
