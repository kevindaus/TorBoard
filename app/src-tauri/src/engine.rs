//! Everything the window can ask for: the account, the communities and how the
//! engine is doing. Nothing goes online until there is an account and its owner
//! has read that others can see their IP address.

use crate::{
    draft::{Draft, Writing},
    keys::{self, Store},
    map::Map,
    place::{self, Choice},
    updates,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs::{self, File, TryLockError},
    io,
    net::{IpAddr, Ipv4Addr, TcpListener, UdpSocket},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use tokio::{sync::Notify, time::timeout};
use torboard_core::{Account, AccountId, RecordId, Time, discover::Limits, plain_name, record::Genesis};
use torboard_engine::{
    CommunityLink, Connect, Member, Replica, Role, Session,
    activity::Event,
    evidence::{What, collect},
    member::{Copy, Summary, Timing},
    news::{Following, News},
    reading::{List, MainTopic, Person, Posts, Query, Whole},
    release::{Release, Shelf},
    replica::Settings,
    search::{Found, Words},
    session::my_id,
};
use torboard_net::{Address, Connection};
use torboard_store::Home;

/// Quitting should not wait long for the network.
const STOP_WITHIN: Duration = Duration::from_secs(3);
const JOIN_WITHIN: Duration = Duration::from_secs(90);
/// Mistakes in a new community show up long before its puzzle is solved.
const MISTAKES_WITHIN: Duration = Duration::from_millis(500);
/// As long as nicknames in records may be.
const MAX_NICKNAME: usize = 40;
const INVITE_ADDRESSES: usize = 4;
/// A stored record can be read after about a second.
const SHOWN_WITHIN: Duration = Duration::from_secs(5);
/// How far the map can reach.
const MAX_STEPS: u32 = 3;
const LOOK_FOR_VPN_EVERY: Duration = Duration::from_secs(2);
/// Members to try again the next time, for when nobody else can introduce them.
const REMEMBERED: usize = 20;
const LOOK_FOR_NEWS_EVERY: Duration = Duration::from_secs(4);
const REMEMBER_EVERY: Duration = Duration::from_secs(60);

/// The agreed settings of a new community.
const POST_SECONDS: u64 = 3;
const JOIN_MINUTES: u64 = 5;
const NEW_ACCOUNT_POSTS: u64 = 10;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Place {
    #[default]
    PasswordStore,
    File,
    /// `account.key`, made by the command-line tool. Its words were shown once
    /// and are not kept.
    Tool,
}

/// `app.json`: this app's own notes. Holds no secrets.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    account: Option<AccountId>,
    nickname: String,
    place: Place,
    backed_up: bool,
    /// The owner knows that others can see their IP address.
    online: bool,
    /// Stays the same, so that invite links keep working.
    port: Option<u16>,
    /// The VPN to keep to.
    only_device: Option<String>,
    /// Look for updates only when asked.
    no_update_checks: bool,
    /// The tutorial was finished or skipped.
    toured: bool,
    /// Goes on without its window. Asked when the window first closes.
    stay: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Starting,
    /// Offline until the owner has an account and agrees to go online.
    SigningUp,
    Running,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Blocked {
    pub account: AccountId,
    pub tag: String,
    pub nickname: String,
    /// Where it wrote something.
    pub communities: Vec<RecordId>,
}

/// Whom the owner hides, and the block lists on this computer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Blocks {
    pub accounts: Vec<Blocked>,
    pub lists: Vec<List>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Me {
    pub account: AccountId,
    pub nickname: String,
    /// The part of the account's ID that people compare.
    pub tag: String,
    pub backed_up: bool,
    /// The words are in an ordinary file, for lack of a password store.
    pub in_file: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Founding {
    pub name: String,
    pub problem: Option<String>,
}

/// Another member's computer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Contact {
    /// Unknown when another member passes the traffic on.
    pub ip: Option<IpAddr>,
    /// The start of its network identity, which is not its owner's account.
    pub peer: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Activity {
    pub copies: Vec<Copy>,
    pub contacts: Vec<Contact>,
    pub events: Vec<Event>,
}

/// How TorBoard connects, and how it could.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Ways {
    /// VPNs that are on, and the chosen one.
    pub vpns: Vec<String>,
    pub only: Option<String>,
}

/// All that the window shows.
#[derive(Debug, Clone, Serialize)]
pub struct View {
    pub state: State,
    pub problem: Option<String>,
    pub folder: PathBuf,
    /// Whether that is the usual one.
    pub usual_folder: bool,
    /// Whether the owner can change it in the app.
    pub can_move: bool,
    pub me: Option<Me>,
    /// The VPN that TorBoard keeps to is off.
    pub vpn_off: bool,
    /// The tutorial was finished or skipped.
    pub toured: bool,
    /// Computers connected right now.
    pub connected: usize,
    pub communities: Vec<Summary>,
    pub founding: Option<Founding>,
    pub writing: Vec<Writing>,
    /// What the owner follows and has not read, the newest first.
    pub news: Vec<News>,
    /// Whether the operating system shows them too.
    pub notifications: bool,
    /// Whether TorBoard goes on without its window, if the owner chose.
    pub stay: Option<bool>,
    /// The window waits for that choice before it closes.
    pub closing: bool,
    /// A newer version that this computer has heard of.
    pub update: Option<String>,
}

/// What closing the window does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Closing {
    Quit,
    Hide,
    Ask,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    /// Saving the words in a file would work instead.
    pub no_store: bool,
    pub message: String,
}

impl From<anyhow::Error> for Problem {
    fn from(error: anyhow::Error) -> Self {
        Self { no_store: false, message: format!("{error:#}") }
    }
}

struct Opened {
    home: Home,
    _lock: File,
}

pub struct Engine {
    folder: PathBuf,
    place: place::Place,
    /// Nothing may be written while the data moves.
    moving: AtomicBool,
    /// The network is stopped for that.
    still: AtomicBool,
    store: Box<dyn Store>,
    opened: OnceLock<Opened>,
    saved: Mutex<Saved>,
    changed: Notify,
    stopping: AtomicBool,
    closing: AtomicBool,
    /// Replaced when the way to connect changes.
    member: Mutex<Option<Arc<Member>>>,
    problem: OnceLock<String>,
    founding: Mutex<Option<(Founding, Arc<AtomicBool>)>>,
    writing: Mutex<Vec<Writing>>,
    following: Mutex<Following>,
    news: Mutex<Vec<News>>,
    /// Held by whoever is solving a puzzle, so that records follow each other.
    pen: tokio::sync::Mutex<()>,
    seen: OnceLock<()>,
    /// New versions of TorBoard to install and pass on.
    shelf: OnceLock<Arc<Shelf>>,
}

/// Two apps in one folder would share a network identity and confuse everyone
/// who talks to them. The command-line tool is not affected.
fn only_one(home: &Home) -> Result<File> {
    let file = File::create(home.path().join("app.lock"))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => bail!("TorBoard is already open in another window."),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn check_nickname(nickname: &str) -> Result<String> {
    let nickname = nickname.split_whitespace().collect::<Vec<_>>().join(" ");
    let nickname = nickname.as_str();
    ensure!(!nickname.is_empty(), "Choose a nickname.");
    ensure!(nickname.chars().count() <= MAX_NICKNAME, "Use at most {MAX_NICKNAME} characters.");
    ensure!(!nickname.chars().any(char::is_control), "Use ordinary characters.");
    ensure!(
        plain_name(nickname) == nickname,
        "Others would see that name as “{}”. Choose another.",
        plain_name(nickname)
    );
    Ok(nickname.to_owned())
}

/// A port nobody is using, for both UDP and TCP. Prefers the one from last
/// time. Windows can keep a port for itself in one of them only.
fn free_port(last: Option<u16>) -> io::Result<u16> {
    let bind = |port| {
        let udp = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let port = udp.local_addr()?.port();
        TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)).map(|_| port)
    };
    let mut found = bind(last.unwrap_or(0));
    for _ in 0..50 {
        found = found.or_else(|_| bind(0));
    }
    found
}

/// Whether an address is worth putting in an invitation.
fn invites(address: &Address) -> bool {
    let text = address.to_string();
    text.contains("/quic-v1") && !text.starts_with("/ip4/127.") && !text.starts_with("/ip6/::1/")
}

/// An address that says who should be there.
fn lasting(connection: &Connection) -> String {
    let address = connection.address.to_string();
    if address.contains("/p2p/") { address } else { format!("{address}/p2p/{}", connection.peer) }
}

impl Engine {
    pub fn new(place: place::Place, store: Box<dyn Store>) -> Self {
        Self {
            folder: place.folder.clone(),
            place,
            moving: AtomicBool::new(false),
            still: AtomicBool::new(false),
            store,
            opened: OnceLock::new(),
            saved: Mutex::default(),
            changed: Notify::new(),
            stopping: AtomicBool::new(false),
            closing: AtomicBool::new(false),
            member: Mutex::default(),
            problem: OnceLock::new(),
            founding: Mutex::default(),
            writing: Mutex::default(),
            following: Mutex::default(),
            news: Mutex::default(),
            pen: Default::default(),
            seen: OnceLock::new(),
            shelf: OnceLock::new(),
        }
    }

    /// Waits until the owner is ready, then stays online until the app closes.
    pub async fn run(self: &Arc<Self>, connect: Connect) {
        let result = self.serve(connect).await;
        if self.stopping.load(Ordering::Relaxed) {
            return;
        }
        let problem = match result {
            Ok(()) => "The network stopped.".to_owned(),
            Err(error) => format!("{error:#}"),
        };
        self.fail(problem);
    }

    pub fn fail(&self, problem: String) {
        tracing::error!(problem, "the engine is not running");
        _ = self.problem.set(problem);
    }

    async fn serve(self: &Arc<Self>, connect: Connect) -> Result<()> {
        let place = self.place.clone();
        tokio::task::spawn_blocking(move || place.check()).await??;
        let home = Home::open(&self.folder).with_context(|| format!("Cannot use {}", self.folder.display()))?;
        let lock_file = only_one(&home)?;
        let mut saved = match fs::read(self.folder.join("app.json")) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("app.json is damaged")?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Saved::default(),
            Err(error) => return Err(error).context("cannot read app.json"),
        };
        if saved.account.is_none()
            && let Some(id) = my_id(&home)?
        {
            saved = Saved { account: Some(id), place: Place::Tool, backed_up: true, ..saved };
        }
        *lock(&self.saved) = saved;
        *lock(&self.following) = self.load_following();
        _ = self.shelf.set(Arc::new(Shelf::open(self.folder.join("updates"), updates::keys())));
        _ = self.opened.set(Opened { home: home.clone(), _lock: lock_file });
        let place = self.place.clone();
        tokio::task::spawn_blocking(move || {
            if let Err(error) = place.clear_old() {
                tracing::warn!(%error, "could not finish changing the folder");
            }
        });

        let me = loop {
            let ready = self.changed.notified();
            let saved = lock(&self.saved).clone();
            if let (Some(me), true) = (saved.account, saved.online) {
                break me;
            }
            ready.await;
        };
        let mut resumed = false;
        loop {
            while self.moving.load(Ordering::Relaxed) {
                self.still.store(true, Ordering::Relaxed);
                _ = timeout(Duration::from_millis(200), self.changed.notified()).await;
            }
            self.still.store(false, Ordering::Relaxed);
            let device = lock(&self.saved).only_device.clone();
            let index = device.as_deref().and_then(torboard_device::state);
            let mut connect = connect.clone();
            connect.offline |= device.is_some() && index.is_none();
            // The usual port would link the VPN's address to the usual one.
            let port = if device.is_some() { 0 } else { free_port(lock(&self.saved).port)? };
            if device.is_none() {
                self.change(|saved| saved.port = Some(port))?;
            }
            connect.only_device = device.clone();
            // Dialled later, so that one that does not answer delays nothing.
            let always_on = std::mem::take(&mut connect.peers);
            let sync_every = Timing::default().sync_every;
            let role = Role::Resident { port, public: vec![], sync_every, torrent_port: 0 };
            let Session { member, incoming } = Session::start(&home, Some(me), &connect, role).await?;
            if let Some(shelf) = self.shelf.get() {
                member.pass_on_releases(shelf.clone());
            }
            *lock(&self.member) = Some(member.clone());
            if !std::mem::replace(&mut resumed, true) {
                self.resume_writing();
            }
            let mut running = tokio::spawn(member.clone().run(incoming));
            tokio::select! {
                _ = &mut running => return Ok(()),
                _ = async { tokio::join!(member.enter(None), self.stay_in_touch(&member, &always_on)) } => {}
                () = self.connection_changed(&device, &index) => {}
            }
            tracing::info!("connecting in another way");
            // Once the network has stopped, so does everything that uses it.
            _ = timeout(STOP_WITHIN, member.stop()).await;
            _ = timeout(STOP_WITHIN, running).await;
        }
    }

    /// Waits until the owner chooses another connection, or the VPN goes off
    /// or comes back.
    async fn connection_changed(&self, device: &Option<String>, index: &Option<String>) {
        while lock(&self.saved).only_device == *device
            && device.as_deref().and_then(torboard_device::state) == *index
            && !self.moving.load(Ordering::Relaxed)
        {
            _ = timeout(LOOK_FOR_VPN_EVERY, self.changed.notified()).await;
        }
    }

    /// Remembers who this computer was connected to in `peers.json`, and dials
    /// them again whenever it is alone. Stays connected to a computer that is
    /// always on, if there is one, to find members and be found.
    async fn stay_in_touch(&self, member: &Member, always_on: &[Address]) {
        let network = member.network();
        let path = self.folder.join("peers.json");
        let read = || fs::read(&path).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let mut known: Vec<String> = read().unwrap_or_default();
        loop {
            let connections = network.connections().await;
            let dial = |address: Address| async { _ = network.dial(address).await };
            let is_here = |a: &Address| connections.iter().any(|c| a.to_string().ends_with(&c.peer.to_string()));
            if !always_on.iter().any(is_here) {
                futures::future::join_all(always_on.iter().cloned().map(dial)).await;
            }
            if connections.is_empty() {
                futures::future::join_all(known.iter().filter_map(|a| a.parse().ok()).map(dial)).await;
            }
            let mut now: Vec<_> = connections.iter().filter(|c| !c.relayed).map(lasting).collect();
            now.extend(known.iter().cloned());
            let mut seen = HashSet::new();
            now.retain(|address| seen.insert(address.clone()));
            now.truncate(REMEMBERED);
            if now != known {
                known = now;
                if let Err(error) = fs::write(&path, serde_json::to_vec_pretty(&known).unwrap_or_default()) {
                    tracing::warn!(%error, "could not remember other members");
                }
            }
            // Someone may just have been reached, so look again soon.
            let wait = if connections.is_empty() { REMEMBER_EVERY / 6 } else { REMEMBER_EVERY };
            tokio::time::sleep(wait).await;
        }
    }

    /// What keeping the data in another folder would mean. Without one, the
    /// usual folder.
    pub fn consider_folder(&self, picked: Option<&Path>) -> Result<Choice> {
        self.place.consider(picked)
    }

    /// Moves the data, or uses what is there already. The app has to start again
    /// afterwards. Only a failure lets this engine go on. `filled` is what the
    /// owner was told about the folder.
    pub async fn change_folder(&self, picked: Option<PathBuf>, filled: bool) -> Result<()> {
        let choice = self.place.consider(picked.as_deref())?;
        ensure!(choice.filled == filled, "Something changed in that folder. Choose it again.");
        if choice.filled || self.opened.get().is_none() {
            return self.place.adopt(&choice.folder);
        }
        let busy = "TorBoard is still signing something. Try again when that is done.";
        ensure!(lock(&self.founding).is_none(), busy);
        let pen = self.pen.try_lock().ok().context(busy)?;
        ensure!(!self.moving.swap(true, Ordering::Relaxed), "It is already moving.");
        self.changed.notify_one();
        let result = self.move_to(choice.folder).await;
        if result.is_ok() {
            // Nothing more is written until the app starts again.
            std::mem::forget(pen);
        } else {
            self.moving.store(false, Ordering::Relaxed);
            self.changed.notify_one();
        }
        result
    }

    async fn move_to(&self, folder: PathBuf) -> Result<()> {
        let quiet = async {
            while lock(&self.member).is_some() && !self.still.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        };
        timeout(STOP_WITHIN * 3, quiet).await.context("TorBoard could not pause. Try again.")?;
        let (place, to) = (self.place.clone(), folder.clone());
        tokio::task::spawn_blocking(move || place.copy(&to)).await??;
        // The owner may have changed something meanwhile, such as a setting.
        let _held = (lock(&self.saved), lock(&self.following), lock(&self.writing));
        self.place.switch(&folder)
    }

    fn home(&self) -> Result<&Home> {
        Ok(&self.opened.get().context("TorBoard is still starting.")?.home)
    }

    pub fn member(&self) -> Result<Arc<Member>> {
        lock(&self.member).clone().context("TorBoard is still starting.")
    }

    /// Changes `app.json`, on disk first.
    fn change(&self, change: impl FnOnce(&mut Saved)) -> Result<()> {
        let mut saved = lock(&self.saved);
        let mut next = saved.clone();
        change(&mut next);
        let path = self.folder.join("app.json");
        let new = path.with_extension("new");
        fs::write(&new, serde_json::to_vec_pretty(&next)?)?;
        fs::rename(&new, &path)?;
        *saved = next;
        drop(saved);
        self.changed.notify_one();
        Ok(())
    }

    pub async fn view(&self) -> View {
        let member = lock(&self.member).clone();
        let saved = lock(&self.saved).clone();
        let problem = self.problem.get().cloned();
        let state = if problem.is_some() {
            State::Failed
        } else if member.is_some() {
            State::Running
        } else if self.opened.get().is_some() && (saved.account.is_none() || !saved.online) {
            State::SigningUp
        } else {
            State::Starting
        };
        if state == State::Running && self.seen.set(()).is_ok() {
            // The test on each operating system waits for this line.
            tracing::info!("the window is connected to the running engine");
        }
        let connected = match &member {
            // Two computers can have several connections between them.
            Some(m) => m.network().connections().await.into_iter().map(|c| c.peer).collect::<HashSet<_>>().len(),
            None => 0,
        };
        View {
            state,
            problem,
            folder: self.folder.clone(),
            usual_folder: self.place.is_usual(),
            can_move: self.place.can_change(),
            toured: saved.toured,
            vpn_off: saved.only_device.as_deref().is_some_and(|d| torboard_device::state(d).is_none()),
            me: saved.account.map(|id| Me {
                account: id,
                nickname: saved.nickname,
                tag: id.tag(),
                backed_up: saved.backed_up,
                in_file: saved.place == Place::File,
            }),
            connected,
            communities: member.as_ref().map(|m| m.communities()).unwrap_or_default(),
            founding: lock(&self.founding).as_ref().map(|(founding, _)| founding.clone()),
            writing: lock(&self.writing).clone(),
            news: lock(&self.news).clone(),
            notifications: !lock(&self.following).quiet,
            stay: saved.stay,
            closing: self.closing.load(Ordering::Relaxed),
            update: self.update().filter(|_| !saved.no_update_checks).map(|r| r.version.to_string()),
        }
    }

    /// Makes a new account.
    pub fn create_account(&self, nickname: &str, in_file: bool) -> Result<(), Problem> {
        let (account, words) = Account::create();
        self.keep_account(account.id(), nickname, &words, in_file, false)
    }

    /// Brings back an account from its 12 words.
    pub fn restore_account(&self, nickname: &str, words: &str, in_file: bool) -> Result<(), Problem> {
        let account = Account::recover(words).context("Those are not the 12 words of an account. Check each one.")?;
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        self.keep_account(account.id(), nickname, &words, in_file, true)
    }

    fn keep_account(
        &self,
        id: AccountId,
        nickname: &str,
        words: &str,
        in_file: bool,
        backed_up: bool,
    ) -> Result<(), Problem> {
        self.home()?;
        let nickname = check_nickname(nickname)?;
        if lock(&self.saved).account.is_some() {
            return Err(anyhow::anyhow!("There is already an account here.").into());
        }
        let place = if in_file {
            keys::save_file(&self.folder, words)?;
            Place::File
        } else {
            // Read back, because an account whose key was not kept is lost.
            let kept = self.store.save(&id, words).and_then(|()| self.store.load(&id));
            match kept {
                Ok(kept) if kept == words => {}
                failed => {
                    let why = failed.err().map_or("it did not keep the key".into(), |e| format!("{e:#}"));
                    tracing::warn!(why, "the password store does not work");
                    let message = format!("This computer’s password store is not available ({why}).");
                    return Err(Problem { no_store: true, message });
                }
            }
            Place::PasswordStore
        };
        Ok(self.change(|saved| *saved = Saved { account: Some(id), nickname, place, backed_up, ..saved.clone() })?)
    }

    pub fn words(&self) -> Result<String> {
        let saved = lock(&self.saved).clone();
        let id = saved.account.context("There is no account yet.")?;
        match saved.place {
            Place::PasswordStore => self.store.load(&id).context("Cannot read this computer’s password store"),
            Place::File => keys::load_file(&self.folder),
            Place::Tool => bail!("The command-line tool showed this account’s words once and did not keep them."),
        }
    }

    pub fn confirm_backup(&self) -> Result<()> {
        self.change(|saved| saved.backed_up = true)
    }

    pub fn go_online(&self) -> Result<()> {
        self.change(|saved| saved.online = true)
    }

    /// Posts from now on carry the new name.
    pub fn rename(&self, nickname: &str) -> Result<()> {
        let nickname = check_nickname(nickname)?;
        self.change(|saved| saved.nickname = nickname)
    }

    pub fn finish_tour(&self) -> Result<()> {
        self.change(|saved| saved.toured = true)
    }

    /// The owner closes the window. Doing so again instead of answering quits,
    /// so that a window that no longer works can always be closed.
    pub fn close(&self) -> Closing {
        let stay = lock(&self.saved).stay;
        match stay {
            _ if self.member().is_err() => Closing::Quit,
            Some(true) => Closing::Hide,
            Some(false) => Closing::Quit,
            None if self.closing.swap(true, Ordering::Relaxed) => Closing::Quit,
            None => Closing::Ask,
        }
    }

    /// The window stays open after all.
    pub fn keep_open(&self) {
        self.closing.store(false, Ordering::Relaxed);
    }

    pub fn stay(&self, on: bool) -> Result<()> {
        self.keep_open();
        self.change(|saved| saved.stay = Some(on))
    }

    pub fn shelf(&self) -> Result<&Arc<Shelf>> {
        self.shelf.get().context("TorBoard is still starting.")
    }

    /// The newest version this computer has heard of, if it is newer than
    /// this one.
    pub fn update(&self) -> Option<Arc<Release>> {
        self.shelf.get()?.newest().filter(|r| r.version > updates::version())
    }

    pub fn looks_for_updates(&self) -> bool {
        !lock(&self.saved).no_update_checks
    }

    pub fn look_for_updates(&self, on: bool) -> Result<()> {
        self.change(|saved| saved.no_update_checks = !on)
    }

    /// The check cannot be kept to a VPN, and GitHub sees who asks.
    pub fn may_ask_github(&self) -> Result<()> {
        let saved = lock(&self.saved);
        ensure!(saved.online, "TorBoard is still offline.");
        ensure!(saved.only_device.is_none(), "TorBoard does not ask GitHub while it connects only through your VPN.");
        Ok(())
    }

    /// Waits until `may_ask_github` says no.
    pub async fn must_not_ask_github(&self) {
        while self.may_ask_github().is_ok() {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }

    /// A community that is still being made is lost when the app closes.
    pub fn ready_to_restart(&self) -> Result<()> {
        let busy = lock(&self.founding).as_ref().is_some_and(|(f, _)| f.problem.is_none());
        ensure!(!busy, "TorBoard is still making your community. Install the update when that is done.");
        Ok(())
    }

    pub fn ways(&self) -> Ways {
        let only = lock(&self.saved).only_device.clone();
        let mut vpns = torboard_device::vpns();
        vpns.extend(only.iter().filter(|d| !vpns.contains(d)).cloned().collect::<Vec<_>>());
        Ways { vpns, only }
    }

    /// Keeps to one VPN from now on, or to the normal connection.
    pub fn keep_to(&self, vpn: Option<String>) -> Result<()> {
        if let Some(name) = &vpn {
            ensure!(self.ways().vpns.contains(name), "That VPN is not on.");
        }
        self.change(|saved| saved.only_device = vpn)
    }

    fn account(&self) -> Result<Account> {
        let saved = lock(&self.saved).clone();
        let account = match saved.place {
            Place::Tool => Account::from_secret(&self.home()?.secret("account.key")?.context("account.key is gone")?),
            _ => Account::recover(&self.words()?)?,
        };
        ensure!(Some(account.id()) == saved.account, "The stored key belongs to another account.");
        Ok(account)
    }

    /// Starts making a community, which takes minutes of computing. Returns
    /// once it is under way.
    pub async fn found(self: &Arc<Self>, name: &str, description: &str) -> Result<()> {
        self.found_with(name, description, JOIN_MINUTES).await
    }

    async fn found_with(self: &Arc<Self>, name: &str, description: &str, join_minutes: u64) -> Result<()> {
        self.member()?;
        let home = self.home()?.clone();
        let (name, description) = (name.trim().to_owned(), description.trim().to_owned());
        let mut nonce = [0; 16];
        getrandom::fill(&mut nonce)?;
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut founding = lock(&self.founding);
            ensure!(!founding.as_ref().is_some_and(|(f, _)| f.problem.is_none()), "Another community is being made.");
            *founding = Some((Founding { name: name.clone(), problem: None }, cancel.clone()));
        }
        let engine = self.clone();
        let work = tokio::task::spawn_blocking(move || {
            let result = engine.account().and_then(|account| {
                let genesis = Genesis {
                    name,
                    description,
                    founder: account.id(),
                    post_seconds: POST_SECONDS,
                    join_minutes,
                    new_account_posts_per_day: NEW_ACCOUNT_POSTS,
                    forked_from: None,
                    nonce: hex::encode(nonce),
                };
                Replica::found(&home, &account, genesis, Time::now(), &cancel).map(drop)
            });
            let mut founding = lock(&engine.founding);
            match &result {
                Err(error) if !cancel.load(Ordering::Relaxed) => {
                    if let Some((founding, _)) = founding.as_mut() {
                        founding.problem = Some(format!("{error:#}"));
                    }
                }
                _ => *founding = None,
            }
            result
        });
        match timeout(MISTAKES_WITHIN, work).await {
            Ok(done) => {
                let result = done?;
                if result.is_err() {
                    *lock(&self.founding) = None;
                }
                result
            }
            Err(_) => Ok(()),
        }
    }

    /// Stops making a community, or puts away the message that it failed.
    pub fn cancel_founding(&self) {
        let mut founding = lock(&self.founding);
        if let Some((state, cancel)) = founding.as_ref() {
            cancel.store(true, Ordering::Relaxed);
            if state.problem.is_some() {
                *founding = None;
            }
        }
    }

    /// Takes one link, or several at once from the owner's other computer.
    /// Returns the first community.
    pub async fn join(&self, links: &str) -> Result<RecordId> {
        // By their start, because pasting into a single line drops the breaks.
        let (before, rest) = links.split_once("torboard:").unwrap_or((links, ""));
        let texts = std::iter::once(before).chain(rest.split("torboard:")).map(str::trim).filter(|t| !t.is_empty());
        let links: Vec<CommunityLink> = texts
            .map(|t| t.parse().ok().context("That is not a community link. It starts with “torboard:”."))
            .collect::<Result<_>>()?;
        let first = links.first().context("Paste a community link first.")?.community;
        let results = futures::future::join_all(links.iter().map(|link| self.join_one(link))).await;
        let joined = results.iter().filter(|r| r.is_ok()).count();
        match results.into_iter().find_map(Result::err) {
            Some(_) if joined > 0 => bail!(
                "Joined {joined} of {} communities. Nobody answered for the rest. Keep TorBoard open on your other computer, then use the same links again.",
                links.len()
            ),
            Some(error) => Err(error),
            None => Ok(first),
        }
    }

    async fn join_one(&self, link: &CommunityLink) -> Result<RecordId> {
        let member = self.member()?;
        if member.communities().iter().any(|c| c.id == link.community) {
            return Ok(link.community);
        }
        let joined = timeout(JOIN_WITHIN, member.join(&link.community, &link.peers)).await;
        if let Err(why) = joined.map_err(anyhow::Error::from).flatten() {
            tracing::warn!(%why, "could not join");
            bail!(
                "Nobody who has this community answered. Ask the person who sent the link to keep TorBoard open, then try again."
            );
        }
        // Whoever was blocked elsewhere stays blocked here.
        let mut blocked = BTreeSet::new();
        let mut followed = BTreeSet::new();
        for community in member.communities() {
            member.read(&community.id, |r| {
                blocked.extend(r.settings.blocked.iter().copied());
                followed.extend(r.settings.followed.iter().copied());
            })?;
        }
        member.choose(&link.community, |s| (s.blocked, s.followed) = (blocked, followed))?;
        Ok(link.community)
    }

    /// A link that brings others to a community, with this computer's
    /// addresses in it.
    pub async fn invite(&self, community: RecordId) -> Result<String> {
        self.invites(&[community]).await
    }

    /// Links to every community, for the owner's other computer.
    pub async fn invite_myself(&self) -> Result<String> {
        let all: Vec<_> = self.member()?.communities().iter().map(|c| c.id).collect();
        self.invites(&all).await
    }

    async fn invites(&self, communities: &[RecordId]) -> Result<String> {
        let mut peers: Vec<_> = self.member()?.network().addresses().await.into_iter().filter(invites).collect();
        peers.sort_by_key(ToString::to_string);
        peers.truncate(INVITE_ADDRESSES);
        let link = |id: &RecordId| CommunityLink { community: *id, peers: peers.clone() }.to_string();
        Ok(communities.iter().map(link).collect::<Vec<_>>().join("\n"))
    }

    pub fn main_topics(&self, community: RecordId) -> Result<Vec<MainTopic>> {
        self.member()?.read(&community, Replica::main_topics)
    }

    pub fn posts(&self, community: RecordId, query: &Query) -> Result<Posts> {
        self.member()?.read(&community, |r| r.posts(query))
    }

    pub fn whole(&self, community: RecordId, post: RecordId) -> Result<Whole> {
        self.member()?.read(&community, |r| r.whole(&post))?.context("This post is not on this computer.")
    }

    /// What all joined communities show about an account.
    pub fn person(&self, account: AccountId, limit: usize) -> Result<Person> {
        let member = self.member()?;
        let mut person = Person::unknown(account);
        for community in member.communities() {
            person = person.and(member.read(&community.id, |r| r.person(&account))?);
        }
        person.written.truncate(limit);
        Ok(person)
    }

    /// Writes a new folder inside `into` and tells where it is.
    pub fn save_evidence(&self, what: &What, into: &Path) -> Result<PathBuf> {
        let member = self.member()?;
        let communities = match what {
            What::Thread { community, .. } | What::Message { community, .. } => vec![*community],
            What::Account { .. } => member.communities().into_iter().map(|c| c.id).collect(),
        };
        let mut parts = Vec::new();
        for community in communities {
            parts.extend(member.read(&community, |r| r.evidence(what))?);
        }
        let evidence = collect(what, parts, Time::now()).context("This is not on this computer.")?;
        fs::create_dir_all(into)?;
        // Never writes into a folder that exists.
        let folder = (1..)
            .map(|n| into.join(if n == 1 { evidence.name.clone() } else { format!("{} {n}", evidence.name) }))
            .find_map(|folder| match fs::create_dir(&folder) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => None,
                made => Some(made.map(|()| folder)),
            })
            .expect("some number is free")?;
        for (name, text) in &evidence.files {
            fs::write(folder.join(name), text)?;
        }
        Ok(folder)
    }

    fn load_following(&self) -> Following {
        let Ok(bytes) = fs::read(self.folder.join("following.json")) else { return Following::default() };
        serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(%error, "following.json is damaged");
            Following::default()
        })
    }

    fn change_following(&self, change: impl FnOnce(&mut Following)) -> Result<()> {
        {
            let mut following = lock(&self.following);
            let mut next = following.clone();
            change(&mut next);
            let (path, new) = (self.folder.join("following.json"), self.folder.join("following.json.new"));
            fs::write(&new, serde_json::to_vec_pretty(&next)?).and_then(|()| fs::rename(new, path))?;
            *following = next;
        }
        self.look_for_news()
    }

    /// Goes through everything stored, so not for every look at the window.
    pub fn look_for_news(&self) -> Result<()> {
        let member = self.member()?;
        let following = lock(&self.following).clone();
        let mut news = Vec::new();
        for community in member.communities() {
            news.extend(member.read(&community.id, |r| r.news(&following))?);
        }
        news.sort_by_key(|n| std::cmp::Reverse(n.time));
        *lock(&self.news) = news;
        Ok(())
    }

    /// Follows a post, or stops doing so.
    pub fn follow_post(&self, post: RecordId, follow: bool) -> Result<()> {
        self.change_following(|f| f.follow_post(post, follow, Time::now()))
    }

    /// Follows new posts in a main topic, or stops doing so.
    pub fn follow_main_topic(&self, community: RecordId, name: &str, follow: bool) -> Result<()> {
        self.change_following(|f| f.follow_main_topic(community, name, follow, Time::now()))
    }

    pub fn follows_post(&self, community: RecordId, post: RecordId) -> Result<bool> {
        let following = lock(&self.following).clone();
        self.member()?.read(&community, |r| r.follows(&post, &following))
    }

    pub fn follows_main_topic(&self, community: RecordId, name: &str) -> bool {
        lock(&self.following).has_main_topic(&community, name)
    }

    /// Notes that the owner has seen a post as it is now, or everything.
    pub fn mark_read(&self, post: Option<RecordId>) -> Result<()> {
        self.change_following(|f| match post {
            Some(post) => _ = f.read.insert(post, Time::now()),
            None => f.all_read = Some(Time::now()),
        })
    }

    pub fn notify(&self, on: bool) -> Result<()> {
        self.change_following(|f| f.quiet = !on)
    }

    /// Looks for news now and then, and hands over what was not there before.
    /// What was still unread when the app closed is not repeated.
    pub async fn watch_news(&self, tell: impl Fn(&[News])) {
        let mut before = None;
        let mut told: Option<HashSet<(RecordId, Time)>> = None;
        loop {
            tokio::time::sleep(LOOK_FOR_NEWS_EVERY).await;
            let Ok(member) = self.member() else { continue };
            let now: Vec<_> = member.communities().into_iter().map(|c| (c.id, c.records, c.hidden)).collect();
            if before.as_ref() == Some(&now) {
                continue;
            }
            before = Some(now);
            if let Err(error) = tokio::task::block_in_place(|| self.look_for_news()) {
                tracing::warn!(%error, "could not look for news");
                continue;
            }
            let (news, quiet) = (lock(&self.news).clone(), lock(&self.following).quiet);
            let all = news.iter().map(|n| (n.post, n.time)).collect();
            if let Some(told) = told.replace(all) {
                let new: Vec<_> = news.into_iter().filter(|n| !told.contains(&(n.post, n.time))).collect();
                if !quiet && !new.is_empty() {
                    tell(&new);
                }
            }
        }
    }

    /// Looks through everything on this computer.
    pub fn search(&self, query: &str, limit: usize) -> Result<Found> {
        let (member, words) = (self.member()?, Words::new(query));
        let search = |found: Found, id| Ok(found.and(member.read(&id, |r| r.search(&words))?, limit));
        member.communities().into_iter().map(|c| c.id).try_fold(Found::default(), search)
    }

    pub fn blocks(&self) -> Result<Blocks> {
        let member = self.member()?;
        let mut accounts: BTreeMap<AccountId, Blocked> = BTreeMap::new();
        let mut lists = Vec::new();
        for community in member.communities() {
            member.read(&community.id, |r| {
                lists.extend(r.lists());
                for account in &r.settings.blocked {
                    let new = || Blocked {
                        account: *account,
                        tag: account.tag(),
                        nickname: String::new(),
                        communities: vec![],
                    };
                    let blocked = accounts.entry(*account).or_insert_with(new);
                    if r.community.by_author(account).next().is_some() {
                        blocked.communities.push(community.id);
                    }
                    if blocked.nickname.is_empty() {
                        blocked.nickname = r.latest_name(account);
                    }
                }
            })?;
        }
        Ok(Blocks { accounts: accounts.into_values().collect(), lists })
    }

    /// Hides an account from the owner in every community, or stops doing so.
    pub fn block(&self, account: AccountId, blocked: bool) -> Result<()> {
        ensure!(lock(&self.saved).account != Some(account), "This is your own account.");
        self.choose_everywhere(|s| {
            if blocked {
                s.blocked.insert(account)
            } else {
                s.blocked.remove(&account)
            };
        })
    }

    /// Keeps block lists from hiding an account, or lets them again.
    pub fn always_show(&self, account: AccountId, always: bool) -> Result<()> {
        self.choose_everywhere(|s| {
            if always {
                s.followed.insert(account)
            } else {
                s.followed.remove(&account)
            };
        })
    }

    fn choose_everywhere(&self, change: impl Fn(&mut Settings)) -> Result<()> {
        let member = self.member()?;
        member.communities().iter().try_for_each(|c| member.choose(&c.id, &change))
    }

    /// Hides the accounts on a member's block list, or stops doing so.
    pub fn follow_list(&self, community: RecordId, publisher: AccountId, follow: bool) -> Result<()> {
        ensure!(lock(&self.saved).account != Some(publisher), "This is your own list.");
        self.member()?.choose(&community, |s| {
            if follow {
                s.lists.insert(publisher)
            } else {
                s.lists.remove(&publisher)
            };
        })
    }

    /// Changes what the owner says about themselves, wherever they have
    /// written before. Elsewhere it would cost minutes of computing.
    pub fn introduce(self: &Arc<Self>, text: &str) -> Result<()> {
        let account = lock(&self.saved).account.context("There is no account yet.")?;
        let member = self.member()?;
        let written_in =
            |id: &RecordId| member.read(id, |r| r.community.by_author(&account).next().is_some()).unwrap_or(false);
        let mut communities: Vec<_> = member.communities().into_iter().map(|c| c.id).collect();
        communities.retain(written_in);
        ensure!(!communities.is_empty(), "Post something in a community first. Your profile is shown where you post.");
        communities.into_iter().try_for_each(|id| self.write(id, Draft::Profile { text: text.into() }))
    }

    /// Communities up to `steps` links away. With 0, only what is known here.
    pub async fn explore(&self, steps: u32) -> Result<Map> {
        let member = self.member()?;
        let joined: Vec<_> = member.communities().into_iter().map(|c| c.id).collect();
        let graph = if steps == 0 {
            member.own_links().await
        } else {
            let limits = Limits { max_depth: steps.min(MAX_STEPS), ..Default::default() };
            member.discover(joined.clone(), vec![], limits).await
        };
        Ok(Map::new(&graph, &joined.into_iter().collect()))
    }

    /// Writes a public link from one joined community to another.
    pub fn link(self: &Arc<Self>, from: RecordId, to: RecordId) -> Result<()> {
        ensure!(from != to, "A community cannot link to itself.");
        let communities = self.member()?.communities();
        let find = |id| communities.iter().find(|c| c.id == id).context("You are not in that community.");
        find(from)?;
        let label = find(to)?.name.clone();
        self.write(from, Draft::Link { to, label })
    }

    /// Signs and stores a record in the background, one at a time. The running
    /// member notices it and sends it out.
    pub fn write(self: &Arc<Self>, community: RecordId, draft: Draft) -> Result<()> {
        let me = lock(&self.saved).clone();
        let account = me.account.context("There is no account yet.")?;
        ensure!(!me.nickname.is_empty(), "Choose a nickname in Settings first.");
        draft.body(&me.nickname).validate()?;
        if let Draft::Edit { to, .. } | Draft::TakeBack { to, .. } = &draft {
            let author = self.member()?.read(&community, |r| r.community.get(to).map(|r| r.author()))?;
            ensure!(author == Some(account), "You can only change what you wrote yourself.");
        }
        let first = self.member()?.read(&community, |r| r.community.by_author(&account).next().is_none())?;
        let id = {
            let mut writing = lock(&self.writing);
            let id = writing.iter().map(|w| w.id + 1).max().unwrap_or(0).max(Time::now().0 as u64);
            writing.push(Writing { id, community, draft, since: Time::now(), first, problem: None });
            self.save_writing(&writing)?;
            id
        };
        self.finish_writing(id);
        Ok(())
    }

    pub fn try_writing_again(self: &Arc<Self>, id: u64) {
        if let Some(writing) = lock(&self.writing).iter_mut().find(|w| w.id == id && w.problem.is_some()) {
            writing.problem = None;
            self.finish_writing(id);
        }
    }

    fn finish_writing(self: &Arc<Self>, id: u64) {
        let engine = self.clone();
        tokio::spawn(async move {
            let _turn = engine.pen.lock().await;
            let Some(writing) = lock(&engine.writing).iter().find(|w| w.id == id).cloned() else { return };
            let community = writing.community;
            let writer = engine.clone();
            let result = tokio::task::spawn_blocking(move || writer.sign(&writing)).await;
            match result.map_err(anyhow::Error::from).flatten() {
                Ok(record) => {
                    // Until it can be read, it still shows as being written.
                    let there = || engine.member()?.read(&community, |r| r.community.knows(&record));
                    let deadline = Instant::now() + SHOWN_WITHIN;
                    while matches!(there(), Ok(false)) && Instant::now() < deadline {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    engine.dismiss_writing(id);
                }
                Err(error) => {
                    if let Some(failed) = lock(&engine.writing).iter_mut().find(|w| w.id == id) {
                        failed.problem = Some(format!("{error:#}"));
                    }
                }
            }
        });
    }

    fn sign(&self, writing: &Writing) -> Result<RecordId> {
        let account = self.account()?;
        let me = account.id();
        let nickname = lock(&self.saved).nickname.clone();
        let mut replica = Replica::open(self.home()?, &writing.community, Some(me))?;
        // The app may have closed right after storing it.
        let own = replica.community.by_author(&me).rev().take_while(|r| r.header.time >= writing.since);
        let done = own.into_iter().find(|r| writing.draft.is(r)).map(|r| r.id);
        if let Some(done) = done {
            return Ok(done);
        }
        Ok(replica.write(&account, writing.draft.body(&nickname), Time::now())?.id)
    }

    fn save_writing(&self, writing: &[Writing]) -> Result<()> {
        let path = self.folder.join("writing.json");
        let new = self.folder.join("writing.json.new");
        fs::write(&new, serde_json::to_vec_pretty(writing)?).and_then(|()| fs::rename(new, path))?;
        Ok(())
    }

    /// Goes on with what was still being written when the app closed.
    fn resume_writing(self: &Arc<Self>) {
        let Ok(bytes) = fs::read(self.folder.join("writing.json")) else { return };
        let mut left: Vec<Writing> = match serde_json::from_slice(&bytes) {
            Ok(left) => left,
            Err(error) => return tracing::warn!(%error, "writing.json is damaged"),
        };
        left.iter_mut().for_each(|w| w.problem = None);
        let ids: Vec<_> = left.iter().map(|w| w.id).collect();
        *lock(&self.writing) = left;
        ids.into_iter().for_each(|id| self.finish_writing(id));
    }

    /// Puts away the message that something could not be written.
    pub fn dismiss_writing(&self, id: u64) {
        let mut writing = lock(&self.writing);
        writing.retain(|w| w.id != id);
        if let Err(error) = self.save_writing(&writing) {
            tracing::warn!(%error, "could not save what is left to write");
        }
    }

    pub async fn activity(&self) -> Result<Activity> {
        let member = self.member()?;
        let mut contacts: Vec<Contact> = Vec::new();
        let mut connections = member.network().connections().await;
        // Several connections to one computer count once, a direct one first.
        connections.sort_by_key(|c| (c.peer, c.relayed));
        connections.dedup_by_key(|c| c.peer);
        for connection in connections {
            let peer = connection.peer.to_string();
            contacts.push(Contact { ip: connection.ip, peer: peer[peer.len().saturating_sub(8)..].into() });
        }
        Ok(Activity { copies: member.copies(), contacts, events: member.events() })
    }

    pub fn pause(&self, community: RecordId, paused: bool) -> Result<()> {
        self.member()?.pause(&community, paused)
    }

    pub async fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        self.cancel_founding();
        if let Ok(member) = self.member() {
            _ = timeout(STOP_WITHIN, member.stop()).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::Known;
    use std::{collections::HashMap, path::Path};
    use torboard_core::record::BlockEntry;
    use torboard_engine::activity;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<AccountId, String>>);

    impl Store for Memory {
        fn save(&self, account: &AccountId, words: &str) -> Result<()> {
            lock(&self.0).insert(*account, words.into());
            Ok(())
        }
        fn load(&self, account: &AccountId) -> Result<String> {
            lock(&self.0).get(account).cloned().context("nothing here")
        }
    }

    struct Broken;

    impl Store for Broken {
        fn save(&self, _: &AccountId, _: &str) -> Result<()> {
            bail!("locked")
        }
        fn load(&self, _: &AccountId) -> Result<String> {
            bail!("locked")
        }
    }

    /// Nothing in these tests goes beyond this computer.
    fn start(folder: &Path, store: impl Store + 'static) -> Arc<Engine> {
        start_with(folder, store, Connect { dht: false, local: false, ..Default::default() })
    }

    fn start_with(folder: &Path, store: impl Store + 'static, connect: Connect) -> Arc<Engine> {
        let engine = Arc::new(Engine::new(place::Place::fixed(folder.into()), Box::new(store)));
        let running = engine.clone();
        tokio::spawn(async move { running.run(connect).await });
        engine
    }

    async fn until(engine: &Engine, done: impl Fn(&View) -> bool) -> View {
        for _ in 0..1200 {
            let view = engine.view().await;
            if done(&view) {
                return view;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("still waiting after a minute: {:?}", engine.view().await);
    }

    async fn online(folder: &Path, nickname: &str) -> Arc<Engine> {
        online_with(folder, nickname, Connect { dht: false, local: false, ..Default::default() }).await
    }

    async fn online_with(folder: &Path, nickname: &str, connect: Connect) -> Arc<Engine> {
        let engine = start_with(folder, Memory::default(), connect);
        until(&engine, |v| v.state == State::SigningUp).await;
        engine.create_account(nickname, false).unwrap();
        engine.go_online().unwrap();
        until(&engine, |v| v.state == State::Running).await;
        engine
    }

    #[test]
    fn a_port_taken_for_tcp_only_is_not_used() {
        let taken = TcpListener::bind((Ipv4Addr::UNSPECIFIED, 0)).unwrap();
        let port = taken.local_addr().unwrap().port();
        assert_ne!(free_port(Some(port)).unwrap(), port);
        drop(taken);
        assert_eq!(free_port(Some(port)).unwrap(), port);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn closing_the_window_asks_once() {
        let folder = tempfile::tempdir().unwrap();
        let engine = online(folder.path(), "kevin").await;
        assert_eq!(engine.close(), Closing::Ask);
        assert!(engine.view().await.closing);
        assert_eq!(engine.close(), Closing::Quit, "a broken window can still be closed");
        engine.keep_open();
        assert_eq!(engine.close(), Closing::Ask);
        engine.stay(true).unwrap();
        assert_eq!((engine.close(), engine.view().await.closing), (Closing::Hide, false));
        engine.stay(false).unwrap();
        assert_eq!(engine.close(), Closing::Quit);
        engine.stop().await;
        let new = start(&folder.path().join("new"), Memory::default());
        until(&new, |v| v.state == State::SigningUp).await;
        assert_eq!(new.close(), Closing::Quit, "nothing runs before signing up");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn stays_offline_until_the_owner_agrees() {
        let folder = tempfile::tempdir().unwrap();
        let engine = start(folder.path(), Memory::default());
        until(&engine, |v| v.state == State::SigningUp).await;
        assert!(engine.create_account("  ", false).is_err());
        engine.create_account(" kevin ", false).unwrap();
        assert!(engine.create_account("again", false).is_err());
        tokio::time::sleep(Duration::from_millis(300)).await;
        let view = engine.view().await;
        assert_eq!(view.state, State::SigningUp);
        let me = view.me.unwrap();
        assert_eq!((me.nickname.as_str(), me.backed_up, me.in_file), ("kevin", false, false));
        assert!(!folder.path().join("network.key").exists());

        engine.go_online().unwrap();
        until(&engine, |v| v.state == State::Running).await;
        let words = engine.words().unwrap();
        assert_eq!(words.split(' ').count(), 12);
        for file in ["app.json", "network.key"] {
            assert!(!fs::read_to_string(folder.path().join(file)).unwrap().contains(&words));
        }
        engine.confirm_backup().unwrap();
        assert!(engine.view().await.me.unwrap().backed_up);
        engine.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn words_bring_an_account_back_on_another_computer() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let old = start(first.path(), Memory::default());
        until(&old, |v| v.state == State::SigningUp).await;
        old.create_account("kevin", false).unwrap();
        let new = start(second.path(), Memory::default());
        until(&new, |v| v.state == State::SigningUp).await;
        assert!(new.restore_account("kevin", "one two three", false).is_err());
        new.restore_account("kevin", &old.words().unwrap().to_uppercase(), false).unwrap();
        let (old, new) = (old.view().await.me.unwrap(), new.view().await.me.unwrap());
        assert_eq!(old.tag, new.tag);
        assert!(new.backed_up);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_missing_password_store_is_never_hidden() {
        let folder = tempfile::tempdir().unwrap();
        let engine = start(folder.path(), Broken);
        until(&engine, |v| v.state == State::SigningUp).await;
        assert!(engine.create_account("kevin", false).unwrap_err().no_store);
        assert!(engine.view().await.me.is_none());
        engine.create_account("kevin", true).unwrap();
        assert!(engine.view().await.me.unwrap().in_file);
        assert_eq!(engine.account().unwrap().id().tag(), engine.view().await.me.unwrap().tag);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn an_account_from_the_command_line_tool_is_used() {
        let folder = tempfile::tempdir().unwrap();
        let (account, _) = Account::create();
        Home::open(folder.path()).unwrap().save_secret("account.key", &account.secret()).unwrap();
        let engine = start(folder.path(), Broken);
        let view = until(&engine, |v| v.state == State::SigningUp).await;
        assert_eq!(view.me.unwrap().tag, account.id().tag());
        assert_eq!(engine.account().unwrap().id(), account.id());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_member_makes_a_community_and_another_joins_it() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (kevin, mara) = tokio::join!(online(first.path(), "kevin"), online(second.path(), "mara"));
        assert!(kevin.found_with("", "", 0).await.is_err());
        assert_eq!(kevin.view().await.founding, None);
        kevin.found_with("Linux", "All about Linux", 0).await.unwrap();
        let view = until(&kevin, |v| !v.communities.is_empty()).await;
        let id = view.communities[0].id;

        assert!(mara.join("not a link").await.is_err());
        // Invitations leave out this address, which only works on one computer.
        let peers = kevin.member().unwrap().network().addresses().await;
        let peers = peers.into_iter().filter(|a| a.to_string().starts_with("/ip4/127.")).collect();
        assert_eq!(mara.join(&CommunityLink { community: id, peers }.to_string()).await.unwrap(), id);
        assert_eq!(mara.view().await.communities[0].name, "Linux");
        assert!(kevin.invite(id).await.unwrap().starts_with(&format!("torboard:{id}")));
        kevin.stop().await;
        mara.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn one_account_is_used_on_two_computers() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let desktop = online(first.path(), "kevin").await;
        let mut ids = Vec::new();
        for name in ["Linux", "Coffee", "Trains"] {
            desktop.found_with(name, "", 0).await.unwrap();
            let view = until(&desktop, |v| v.founding.is_none() && v.communities.len() > ids.len()).await;
            ids.extend(view.communities.iter().map(|c| c.id).filter(|id| !ids.contains(id)).collect::<Vec<_>>());
        }
        let laptop = start(second.path(), Memory::default());
        until(&laptop, |v| v.state == State::SigningUp).await;
        laptop.restore_account("kevin", &desktop.words().unwrap(), false).unwrap();
        laptop.go_online().unwrap();
        until(&laptop, |v| v.state == State::Running).await;
        assert_eq!(desktop.invite_myself().await.unwrap().matches("torboard:").count(), 3);

        // As pasted into a single line, with addresses that work in this test.
        let peers = desktop.member().unwrap().network().addresses().await;
        let peers: Vec<_> = peers.into_iter().filter(|a| a.to_string().starts_with("/ip4/127.")).collect();
        let link = |id: &RecordId| CommunityLink { community: *id, peers: peers.clone() }.to_string();
        assert!(laptop.join(&format!("{} oops", link(&ids[0]))).await.is_err());
        assert_eq!(laptop.join(&ids.iter().map(link).collect::<String>()).await.unwrap(), ids[0]);
        assert_eq!(laptop.view().await.communities.len(), 3);

        // Both write before either has heard from the other.
        let post = |title: &str| Draft::Post { main_topic: None, title: title.into(), text: "Hi".into() };
        desktop.write(ids[0], post("From my desktop")).unwrap();
        laptop.write(ids[0], post("From my laptop")).unwrap();
        for computer in [&desktop, &laptop] {
            until(computer, |v| v.writing.is_empty() && v.communities.iter().any(|c| c.topics == 2)).await;
        }
        let me = desktop.account().unwrap().id();
        let query = Query { limit: 10, ..Default::default() };
        for computer in [&desktop, &laptop] {
            let cards = computer.posts(ids[0], &query).unwrap().cards;
            assert!(cards.len() == 2 && cards.iter().all(|c| c.author.account == me));
            assert!(computer.view().await.news.is_empty(), "nobody is told about their own posts");
        }
        desktop.stop().await;
        laptop.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_post_and_its_reply_reach_the_other_member() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (kevin, mara) = tokio::join!(online(first.path(), "kevin"), online(second.path(), "mara"));
        kevin.found_with("Linux", "", 0).await.unwrap();
        let id = until(&kevin, |v| !v.communities.is_empty()).await.communities[0].id;
        let peers = kevin.member().unwrap().network().addresses().await;
        let peers = peers.into_iter().filter(|a| a.to_string().starts_with("/ip4/127.")).collect();
        mara.join(&CommunityLink { community: id, peers }.to_string()).await.unwrap();

        let post = |title: &str| Draft::Post { main_topic: None, title: title.into(), text: " Hi\r\nall ".into() };
        assert!(kevin.write(id, post(" ")).is_err(), "a post needs a title");
        kevin.write(id, post("Hello")).unwrap();
        assert_eq!(kevin.view().await.writing.len(), 1);
        until(&mara, |v| v.communities[0].topics == 1).await;
        let query = Query { limit: 10, ..Default::default() };
        let card = mara.posts(id, &query).unwrap().cards.remove(0);
        assert_eq!((card.title.as_str(), card.excerpt.as_str()), ("Hello", "Hi\nall"));
        mara.write(id, Draft::Reply { post: card.id, to: card.id, text: "Hi Kevin".into() }).unwrap();
        until(&kevin, |v| v.writing.is_empty() && v.communities[0].replies == 1).await;
        // The founding record counts too.
        until(&kevin, |v| v.communities[0].receipts == 2).await;
        let entries = kevin.whole(id, card.id).unwrap().entries;
        assert_eq!(entries.iter().map(|e| e.received).collect::<Vec<_>>(), [Some(1), None]);

        let (into, what) = (first.path().join("saved"), What::Account { account: kevin.account().unwrap().id() });
        let one = kevin.save_evidence(&what, &into).unwrap();
        let two = kevin.save_evidence(&what, &into).unwrap();
        assert_eq!(two.to_str().unwrap(), format!("{} 2", one.display()));
        assert_eq!(fs::read_dir(two).unwrap().count(), 4);

        let found = kevin.search("MARA", 5).unwrap();
        assert_eq!((found.people[0].nickname.as_str(), found.posts.len()), ("mara", 0));
        let found = kevin.search("h", 5).unwrap().posts;
        assert_eq!(found.iter().map(|h| h.reply).collect::<Vec<_>>(), [false, true], "the title counts more");
        assert_eq!(kevin.search("hi kevin", 5).unwrap().posts[0].message, entries[1].id);
        assert_eq!(kevin.search(" ", 5).unwrap(), Found::default());

        let (post, to) = (card.id, entries[1].id);
        let theirs = Draft::Edit { post, to, text: "Mine".into() };
        assert!(kevin.write(id, theirs).is_err(), "somebody else wrote it");
        mara.write(id, Draft::Edit { post, to, text: "Hello Kevin".into() }).unwrap();
        kevin.write(id, Draft::TakeBack { post, to: post }).unwrap();
        for engine in [&kevin, &mara] {
            until(engine, |v| v.communities[0].records == 5).await;
            let entries = engine.whole(id, post).unwrap().entries;
            assert!(entries[0].withdrawn);
            let person = engine.person(entries[1].author.account, 10).unwrap();
            assert_eq!((person.names[0].0.as_str(), person.total), ("mara", 1));
            assert_eq!(
                (person.written[0].title.as_str(), person.written[0].excerpt.as_str()),
                ("Hello", "Hello Kevin")
            );
            assert_eq!((entries[1].text.as_str(), entries[1].original.as_deref()), ("Hello Kevin", Some("Hi Kevin")));
        }

        let account = mara.view().await.me.unwrap().account;
        mara.rename("marie").unwrap();
        mara.introduce("I fix routers.").unwrap();
        until(&kevin, |v| v.communities[0].records == 6).await;
        let person = kevin.person(account, 0).unwrap();
        assert_eq!(person.names.iter().map(|(name, _)| name.as_str()).collect::<Vec<_>>(), ["marie", "mara"]);
        assert_eq!((person.about.unwrap().0.as_str(), person.written.len(), person.total), ("I fix routers.", 0, 1));
        kevin.stop().await;
        mara.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn news_comes_from_what_the_owner_follows() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (kevin, mara) = tokio::join!(online(first.path(), "kevin"), online(second.path(), "mara"));
        kevin.found_with("Linux", "", 0).await.unwrap();
        let id = until(&kevin, |v| !v.communities.is_empty()).await.communities[0].id;
        let peers = kevin.member().unwrap().network().addresses().await;
        let peers = peers.into_iter().filter(|a| a.to_string().starts_with("/ip4/127.")).collect();
        mara.join(&CommunityLink { community: id, peers }.to_string()).await.unwrap();
        mara.follow_main_topic(id, "Kernel", true).unwrap();
        assert!(mara.follows_main_topic(id, " kernel"));

        let post =
            |title: &str| Draft::Post { main_topic: Some("kernel".into()), title: title.into(), text: "Hi".into() };
        kevin.write(id, post("Hello")).unwrap();
        until(&mara, |v| v.communities[0].topics == 1).await;
        mara.look_for_news().unwrap();
        let news = mara.view().await.news;
        assert_eq!((news.len(), news[0].title.as_str(), news[0].replies), (1, "Hello", 0));
        let post = news[0].post;
        mara.mark_read(Some(post)).unwrap();
        assert!(mara.view().await.news.is_empty());

        for text in ["One", "Two"] {
            mara.write(id, Draft::Reply { post, to: post, text: text.into() }).unwrap();
        }
        until(&kevin, |v| v.communities[0].replies == 2).await;
        kevin.look_for_news().unwrap();
        let news = kevin.view().await.news;
        assert_eq!((news.len(), news[0].replies, news[0].excerpt.as_str()), (1, 2, "Two"), "its author follows it");
        assert!(kevin.follows_post(id, post).unwrap());
        kevin.follow_post(post, false).unwrap();
        assert!(kevin.view().await.news.is_empty() && !kevin.follows_post(id, post).unwrap());
        kevin.stop().await;
        mara.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn blocks_and_block_lists_hide_accounts() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (kevin, mara) = tokio::join!(online(first.path(), "kevin"), online(second.path(), "mara"));
        kevin.found_with("Linux", "", 0).await.unwrap();
        kevin.found_with("Games", "", 0).await.unwrap();
        let view = until(&kevin, |v| v.communities.len() == 2).await;
        let ids: Vec<_> = view.communities.iter().map(|c| c.id).collect();
        let peers = kevin.member().unwrap().network().addresses().await;
        let peers: Vec<_> = peers.into_iter().filter(|a| a.to_string().starts_with("/ip4/127.")).collect();
        let link = |community| CommunityLink { community, peers: peers.clone() }.to_string();
        mara.join(&link(ids[0])).await.unwrap();

        let me = |view: View| view.me.unwrap().account;
        let (kevins, spammer) = (me(kevin.view().await), Account::create().0.id());
        let draft = Draft::Post { main_topic: None, title: "Hello".into(), text: "Hi".into() };
        kevin.write(ids[0], draft).unwrap();
        until(&mara, |v| v.communities[0].topics == 1).await;
        let query = Query { limit: 10, ..Default::default() };
        mara.block(kevins, true).unwrap();
        assert!(mara.block(me(mara.view().await), true).is_err());
        assert_eq!(mara.posts(ids[0], &query).unwrap().hidden, 1);
        mara.join(&link(ids[1])).await.unwrap();
        let blocked = mara.blocks().unwrap().accounts;
        assert_eq!((blocked.len(), blocked[0].nickname.as_str()), (1, "kevin"));
        assert!(mara.view().await.communities.iter().all(|c| c.hidden == 1), "also where it joined later");
        mara.block(kevins, false).unwrap();
        assert_eq!(mara.posts(ids[0], &query).unwrap().hidden, 0);

        let entry = BlockEntry { account: spammer, reason: "Ads".into(), example: None };
        kevin.write(ids[0], Draft::Blocklist { title: "Spam".into(), entries: vec![entry] }).unwrap();
        until(&mara, |_| !mara.blocks().unwrap().lists.is_empty()).await;
        assert!(!mara.blocks().unwrap().lists[0].followed);
        mara.follow_list(ids[0], kevins, true).unwrap();
        assert_eq!(mara.person(spammer, 0).unwrap().hidden.unwrap(), "Hidden by the list “Spam”: Ads");
        mara.always_show(spammer, true).unwrap();
        assert_eq!(mara.person(spammer, 0).unwrap().hidden, None);
        kevin.stop().await;
        mara.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn writing_goes_on_after_a_restart_and_happens_once() {
        let folder = tempfile::tempdir().unwrap();
        let kevin = online(folder.path(), "kevin").await;
        kevin.found_with("Linux", "", 0).await.unwrap();
        let id = until(&kevin, |v| !v.communities.is_empty()).await.communities[0].id;
        let since = Time::now();
        let draft = |name: &str| Draft::MainTopic { name: name.into(), description: String::new() };
        kevin.write(id, draft("Kernel")).unwrap();
        until(&kevin, |v| v.writing.is_empty()).await;
        // As if the app had closed before noting that Kernel was stored, and
        // before it started on Distros.
        let left = |n, name| Writing { id: n, community: id, draft: draft(name), since, first: false, problem: None };
        kevin.save_writing(&[left(1, "Kernel"), left(2, "Distros")]).unwrap();
        kevin.resume_writing();
        until(&kevin, |v| v.writing.is_empty()).await;
        let mut names: Vec<_> = kevin.main_topics(id).unwrap().into_iter().map(|t| t.name).collect();
        names.sort();
        assert_eq!(names, ["Distros", "Kernel"]);
        let first = names[0].to_uppercase();
        assert_eq!(kevin.search(&first, 5).unwrap().main_topics[0].name, names[0]);
        assert_eq!(kevin.view().await.communities[0].records, 3);
        assert_eq!(fs::read_to_string(folder.path().join("writing.json")).unwrap(), "[]");
        kevin.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_map_shows_what_other_members_link_to() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (kevin, mara) = tokio::join!(online(first.path(), "kevin"), online(second.path(), "mara"));
        for (n, name) in ["Linux", "Games"].into_iter().enumerate() {
            kevin.found_with(name, "", 0).await.unwrap();
            until(&kevin, |v| v.communities.len() == n + 1 && v.founding.is_none()).await;
        }
        let ids: HashMap<_, _> = kevin.view().await.communities.into_iter().map(|c| (c.name, c.id)).collect();
        let (linux, games) = (ids["Linux"], ids["Games"]);
        assert!(kevin.link(linux, linux).is_err());
        kevin.link(linux, games).unwrap();
        kevin.link(games, linux).unwrap();
        assert_eq!(kevin.view().await.writing.len(), 2);
        until(&kevin, |v| v.writing.is_empty() && v.communities.iter().all(|c| c.records == 2)).await;
        let map = kevin.explore(0).await.unwrap();
        assert_eq!((map.links.len(), map.loops.len(), map.more), (2, 1, false));

        let peers = kevin.member().unwrap().network().addresses().await;
        let peers = peers.into_iter().filter(|a| a.to_string().starts_with("/ip4/127.")).collect();
        mara.join(&CommunityLink { community: linux, peers }.to_string()).await.unwrap();
        let known = |map: &Map| map.places.iter().find(|p| p.id == games).map(|p| (p.name.clone(), p.known));
        assert_eq!(known(&mara.explore(0).await.unwrap()), Some(("Games".into(), Known::Unreachable)));
        let map = mara.explore(1).await.unwrap();
        assert_eq!(known(&map), Some(("Games".into(), Known::Found)));

        let activity = mara.activity().await.unwrap();
        assert_eq!((activity.copies.len(), activity.contacts.len()), (1, 1));
        assert!(activity.copies[0].bytes > 0 && activity.copies[0].syncing.last.is_some());
        assert!(activity.events.iter().any(|e| matches!(e.what, activity::What::Synced { records: 1, .. })));

        kevin.pause(games, true).unwrap();
        assert!(kevin.view().await.communities.iter().any(|c| c.paused));
        let link = map.places.iter().find(|p| p.id == games).unwrap().link.clone();
        assert!(mara.join(&link).await.is_err(), "a paused community is not shared");
        kevin.pause(games, false).unwrap();
        mara.join(&link).await.unwrap();
        kevin.stop().await;
        mara.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn everything_stays_readable_while_the_vpn_is_off() {
        let folder = tempfile::tempdir().unwrap();
        let kevin = online(folder.path(), "kevin").await;
        kevin.found_with("Linux", "", 0).await.unwrap();
        until(&kevin, |v| v.communities.len() == 1).await;
        assert!(kevin.keep_to(Some("../eth0".into())).is_err());
        let before = kevin.member().unwrap();
        assert!(!before.network().addresses().await.is_empty());

        // As if a VPN was chosen before and is off now.
        kevin.change(|saved| saved.only_device = Some("vpn-that-is-off".into())).unwrap();
        for _ in 0..100 {
            if !Arc::ptr_eq(&before, &kevin.member().unwrap()) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let view = until(&kevin, |v| v.vpn_off && v.communities.len() == 1).await;
        assert_eq!((view.state, view.connected), (State::Running, 0));
        let now = kevin.member().unwrap();
        assert!(!Arc::ptr_eq(&before, &now));
        assert!(now.network().addresses().await.is_empty() && before.network().addresses().await.is_empty());
        assert!(now.network().dial("/ip4/127.0.0.1/udp/4001/quic-v1".parse().unwrap()).await.is_err());
        assert_eq!(kevin.ways().only.as_deref(), Some("vpn-that-is-off"));

        kevin.keep_to(None).unwrap();
        for _ in 0..100 {
            if !kevin.member().unwrap().network().addresses().await.is_empty() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("did not go back to the normal connection");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn members_find_each_other_again_after_a_restart() {
        let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (kevin, mara) = tokio::join!(online(first.path(), "kevin"), online(second.path(), "mara"));
        let peers = kevin.member().unwrap().network().addresses().await;
        let address = peers.iter().find(|a| a.to_string().starts_with("/ip4/127.")).unwrap();
        // As if left behind by an earlier run.
        let third = tempfile::tempdir().unwrap();
        fs::write(third.path().join("peers.json"), serde_json::to_vec(&[address.to_string()]).unwrap()).unwrap();
        let again = online(third.path(), "rin").await;
        until(&again, |v| v.connected == 1).await;
        assert_eq!(mara.view().await.connected, 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn strangers_meet_through_an_always_on_computer() {
        let folders = [(); 3].map(|()| tempfile::tempdir().unwrap());
        let port = free_port(None).unwrap();
        let public: Address = format!("/ip4/127.0.0.1/udp/{port}/quic-v1").parse().unwrap();
        let alone = Connect { dht: false, local: false, ..Default::default() };
        let role = Role::Resident {
            port,
            public: vec![public.clone()],
            sync_every: Duration::from_secs(600),
            torrent_port: 0,
        };
        let home = Home::open(folders[2].path()).unwrap();
        let Session { member, incoming } = Session::start(&home, None, &alone, role).await.unwrap();
        tokio::spawn(member.clone().run(incoming));
        let named =
            member.network().addresses().await.into_iter().find(|a| a.to_string().contains(&public.to_string()));
        // One that is gone holds nobody up.
        let gone = "/ip4/127.0.0.1/udp/9/quic-v1/p2p/12D3KooWNPMmtB7thQSVUGwJTsJis2VP8tEQXkgPa9YxqciDk4HP".parse();
        let peers: Vec<Address> = vec![gone.unwrap(), named.unwrap()];
        let with = Connect { peers, ..alone };
        let kevin = online_with(folders[0].path(), "kevin", with.clone()).await;
        let mara = online_with(folders[1].path(), "mara", with).await;
        until(&kevin, |v| v.connected >= 1).await;
        until(&mara, |v| v.connected >= 1).await;
        kevin.found_with("Linux", "", 0).await.unwrap();
        let id = until(&kevin, |v| !v.communities.is_empty()).await.communities[0].id;
        // The link names the community and nobody's address.
        let link = CommunityLink { community: id, peers: vec![] }.to_string();
        for attempt in 0.. {
            match mara.join(&link).await {
                Ok(_) => break,
                Err(error) => assert!(attempt < 20, "{error:#}"),
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        assert_eq!(mara.view().await.communities[0].name, "Linux");
        assert!(member.communities().is_empty(), "the one in the middle holds nothing of it");
        kevin.stop().await;
        mara.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn making_a_community_can_be_stopped() {
        let folder = tempfile::tempdir().unwrap();
        let engine = online(folder.path(), "kevin").await;
        engine.found_with("Linux", "", 120).await.unwrap();
        assert_eq!(engine.view().await.founding.unwrap().name, "Linux");
        assert!(engine.found_with("Another", "", 0).await.is_err());
        engine.cancel_founding();
        until(&engine, |v| v.founding.is_none()).await;
        assert!(engine.view().await.communities.is_empty());
        engine.stop().await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_second_app_in_the_same_folder_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let first = start(folder.path(), Memory::default());
        until(&first, |v| v.state == State::SigningUp).await;
        let second = start(folder.path(), Memory::default());
        let view = until(&second, |v| v.state == State::Failed).await;
        assert!(view.problem.unwrap().contains("already open"));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_that_cannot_be_used_is_reported() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("file");
        fs::write(&file, "").unwrap();
        until(&start(&file, Memory::default()), |v| v.state == State::Failed).await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_data_moves_while_the_app_runs() {
        let (usual, drive) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let find = || place::Place::find(usual.path().into()).unwrap();
        let run = |place: place::Place| {
            let engine = Arc::new(Engine::new(place, Box::new(Memory::default())));
            let running = engine.clone();
            let connect = Connect { dht: false, local: false, ..Default::default() };
            tokio::spawn(async move { running.run(connect).await });
            engine
        };
        let kevin = run(find());
        until(&kevin, |v| v.state == State::SigningUp).await;
        kevin.create_account("kevin", false).unwrap();
        kevin.go_online().unwrap();
        until(&kevin, |v| v.state == State::Running).await;
        kevin.found_with("Linux", "", 0).await.unwrap();
        let id = until(&kevin, |v| !v.communities.is_empty()).await.communities[0].id;

        // Nothing changes when it cannot be done, and the app goes on.
        fs::write(drive.path().join("holiday.jpg"), "").unwrap();
        fs::create_dir(drive.path().join("TorBoard")).unwrap();
        fs::write(drive.path().join("TorBoard/other"), "").unwrap();
        assert!(kevin.change_folder(Some(drive.path().into()), false).await.is_err());
        assert!(kevin.change_folder(Some(drive.path().into()), true).await.is_err());
        assert!(!find().changed);
        fs::remove_dir_all(drive.path().join("TorBoard")).unwrap();

        kevin.change_folder(Some(drive.path().into()), false).await.unwrap();
        kevin.stop().await;
        drop(kevin);
        let place = find();
        assert!(place.changed);
        // Windows has two ways to write the same path.
        let full = |path: &Path| fs::canonicalize(path).unwrap();
        assert_eq!(full(&place.folder), full(drive.path()).join("TorBoard"));

        let kevin = run(place);
        let view = until(&kevin, |v| v.state == State::Running && !v.communities.is_empty()).await;
        assert_eq!((view.communities[0].id, view.me.unwrap().nickname.as_str()), (id, "kevin"));
        assert!(!view.usual_folder && view.can_move);
        for _ in 0..50 {
            if !usual.path().join("app.json").exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!usual.path().join("app.json").exists() && !usual.path().join("communities").exists());
    }
}
