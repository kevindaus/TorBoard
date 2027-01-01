//! `torboard`: the command-line prototype.

mod show;

use anyhow::{Context, Result, bail, ensure};
use clap::{Args, Parser, Subcommand};
use std::{
    collections::BTreeSet,
    io::Write,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, atomic::AtomicBool},
    time::{Duration, Instant},
};
use torboard_core::{
    Account, AccountId, Body, RecordId, Time,
    discover::Limits,
    record::{BlockEntry, Blocklist, Edit, Genesis, MainTopic, Post, Reference, Retract, Topic},
};
use torboard_engine::{
    CommunityLink, Member, Replica, Role, Session, always_on, release::Shelf, replica::Settings, segment,
    session::my_id,
};
use torboard_net::Address;
use torboard_store::Home;

/// Between looks for installers to keep for others.
const COLLECT_EVERY: Duration = Duration::from_secs(5 * 60);

#[derive(Parser)]
#[command(name = "torboard", version, about = "A forum with no server. Prototype, not ready for real use.")]
struct Cli {
    /// Folder for the account and communities.
    #[arg(long, global = true, env = "TORBOARD_HOME", default_value = "torboard-data")]
    home: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Create, restore or show your account.
    #[command(subcommand)]
    Account(AccountCommand),
    /// Create, join or list communities.
    #[command(subcommand)]
    Community(CommunityCommand),
    /// Add a main topic, a subject to sort topics under.
    MainTopic {
        community: CommunityLink,
        name: String,
        #[arg(long, default_value = "")]
        description: String,
    },
    /// Start a topic.
    Topic {
        community: CommunityLink,
        #[arg(long)]
        nick: String,
        #[arg(long)]
        title: String,
        /// The main topic it belongs to.
        #[arg(long)]
        main: Option<String>,
        text: String,
    },
    /// Answer a topic or a post.
    Reply {
        community: CommunityLink,
        /// The first digits of the record's ID are enough.
        to: String,
        #[arg(long)]
        nick: String,
        text: String,
    },
    /// Replace the text of your own post. Earlier versions stay readable.
    Edit { community: CommunityLink, post: String, text: String },
    /// Collapse your own post. The text stays on record.
    Retract { community: CommunityLink, post: String },
    /// Read a community. Works offline.
    Read {
        community: CommunityLink,
        /// Also show hidden posts.
        #[arg(long)]
        all: bool,
    },
    /// Link to other communities.
    #[command(subcommand)]
    Ref(RefCommand),
    /// Follow links from community to community.
    Discover {
        start: CommunityLink,
        #[arg(long, default_value_t = 3)]
        depth: u32,
        #[command(flatten)]
        connect: Connect,
    },
    /// Choose what you see.
    #[command(subcommand)]
    Filter(FilterCommand),
    /// Pack, fetch and check history files.
    #[command(subcommand)]
    Segment(SegmentCommand),
    /// Stay online: receive, pass on and share.
    Run {
        #[command(flatten)]
        connect: Connect,
        /// UDP and TCP port. 0 picks a free one.
        #[arg(long, default_value_t = 0)]
        port: u16,
        /// An address others can reach, such as /ip4/203.0.113.5/udp/4001/quic-v1.
        /// Makes this peer an entry point and relay.
        #[arg(long)]
        public: Vec<Address>,
        /// Seconds between syncs.
        #[arg(long, default_value_t = 600)]
        sync_every: u64,
        #[arg(long, default_value_t = 0)]
        torrent_port: u16,
    },
}

#[derive(Subcommand)]
enum AccountCommand {
    Create,
    /// Restore an account from its 12 words, typed after the command starts.
    Recover,
    Show,
}

#[derive(Subcommand)]
enum CommunityCommand {
    Create {
        name: String,
        #[arg(long, default_value = "")]
        description: String,
        /// Computing time each post costs its author.
        #[arg(long, default_value_t = 3)]
        post_seconds: u64,
        /// Computing time a new account costs, once.
        #[arg(long, default_value_t = 5)]
        join_minutes: u64,
        #[arg(long, default_value_t = 10)]
        new_account_posts_per_day: u64,
    },
    Join {
        link: CommunityLink,
        #[command(flatten)]
        connect: Connect,
    },
    List,
}

#[derive(Subcommand)]
enum RefCommand {
    Add {
        community: CommunityLink,
        target: CommunityLink,
        #[arg(long)]
        label: String,
        #[arg(long, default_value = "")]
        note: String,
    },
    Remove {
        community: CommunityLink,
        target: CommunityLink,
    },
    List {
        community: CommunityLink,
    },
}

#[derive(Subcommand)]
enum FilterCommand {
    /// Hide an account. Only you see the difference.
    Block {
        community: CommunityLink,
        account: AccountId,
    },
    Unblock {
        community: CommunityLink,
        account: AccountId,
    },
    /// Never let a block list hide this account.
    Follow {
        community: CommunityLink,
        account: AccountId,
    },
    /// Hide, and stop storing and passing on, everyone on this person's list.
    FollowList {
        community: CommunityLink,
        publisher: AccountId,
    },
    UnfollowList {
        community: CommunityLink,
        publisher: AccountId,
    },
    /// Publish a block list. It replaces your previous one.
    PublishList {
        community: CommunityLink,
        #[arg(long)]
        title: String,
        #[arg(long)]
        reason: String,
        accounts: Vec<AccountId>,
    },
}

#[derive(Subcommand)]
enum SegmentCommand {
    /// Pack loose records into a history file and publish the list of files.
    Seal { community: CommunityLink },
    /// Download the history files you lack and check them.
    Fetch {
        community: CommunityLink,
        #[command(flatten)]
        connect: Connect,
        /// Use only this way of downloading.
        #[arg(long, value_enum)]
        only: Option<Way>,
        /// BitTorrent address to try first.
        #[arg(long)]
        torrent_peer: Vec<SocketAddr>,
    },
    /// Check a history file. Finds a single changed byte.
    Verify { community: CommunityLink, file: PathBuf },
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
enum Way {
    Bittorrent,
    Direct,
}

#[derive(Args, Clone)]
struct Connect {
    /// Address of a peer to connect to. Can be given more than once.
    #[arg(long)]
    peer: Vec<Address>,
    /// Do not use the public BitTorrent network to find peers.
    #[arg(long)]
    no_dht: bool,
    /// Do not look for peers on the local network.
    #[arg(long)]
    no_local: bool,
    /// Use only this network interface, such as a VPN's. TorBoard goes
    /// offline if it drops, and needs a restart once it is back. Implies
    /// --no-dht and --no-local, which would use the normal connection.
    #[arg(long)]
    only_device: Option<String>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_env("TORBOARD_LOG")
        .unwrap_or_else(|_| "error,torboard_engine=info,torboard_net=info,torboard=info".into());
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_ansi(false)
        .init();
    let cli = Cli::parse();
    let home = Home::open(&cli.home).with_context(|| format!("cannot use {}", cli.home.display()))?;
    match cli.command {
        Command::Account(command) => account(&home, command),
        Command::Community(command) => community(&home, command).await,
        Command::MainTopic { community, name, description } => {
            post(&home, &community, |_| Ok(Body::MainTopic(MainTopic { name, description })))
        }
        Command::Topic { community, nick, title, main, text } => post(&home, &community, |_| {
            Ok(Body::Topic(Topic { nickname: nick, main_topic: main, title, text, files: vec![] }))
        }),
        Command::Reply { community, to, nick, text } => post(&home, &community, |replica| {
            let target = find(replica, &to)?;
            let topic = match &replica.community.get(&target).context("not found")?.body {
                Body::Topic(_) => target,
                Body::Post(p) => p.topic,
                _ => bail!("only topics and posts can be answered"),
            };
            Ok(Body::Post(Post { nickname: nick, topic, reply_to: target, text, files: vec![] }))
        }),
        Command::Edit { community, post: id, text } => {
            post(&home, &community, |r| Ok(Body::Edit(Edit { target: own(&home, r, &id)?, text })))
        }
        Command::Retract { community, post: id } => {
            post(&home, &community, |r| Ok(Body::Retract(Retract { target: own(&home, r, &id)? })))
        }
        Command::Read { community, all } => {
            let replica = open(&home, &community)?;
            print!("{}", show::community(&replica, all));
            Ok(())
        }
        Command::Ref(command) => reference(&home, command),
        Command::Discover { start, depth, connect } => {
            let session = Session::start(&home, my_id(&home)?, &connect.options(), Role::Visitor).await?;
            let limits = Limits { max_depth: depth, ..Default::default() };
            let hints = start.peers.iter().chain(&connect.peer).cloned().collect();
            let graph = session.member.discover(vec![start.community], hints, limits).await;
            print!("{}", show::graph(&graph));
            Ok(())
        }
        Command::Filter(command) => filter_command(&home, command),
        Command::Segment(command) => segments(&home, command).await,
        Command::Run { connect, port, public, sync_every, torrent_port } => {
            let role = Role::Resident { port, public, sync_every: Duration::from_secs(sync_every), torrent_port };
            run(&home, &connect, role).await
        }
    }
}

fn my_account(home: &Home) -> Result<Account> {
    let secret = home.secret("account.key")?.context("no account here yet. Run: torboard account create")?;
    Ok(Account::from_secret(&secret))
}

fn open(home: &Home, link: &CommunityLink) -> Result<Replica> {
    Replica::open(home, &link.community, my_id(home)?)
}

/// Finds a record by the first digits of its ID.
fn find(replica: &Replica, start: &str) -> Result<RecordId> {
    ensure!(start.len() >= 4, "give at least 4 digits of the ID");
    let mut found = replica.community.records().map(|r| r.id).filter(|id| id.to_string().starts_with(start));
    let id = found.next().with_context(|| format!("no record starts with {start}"))?;
    ensure!(found.next().is_none(), "more than one record starts with {start}");
    Ok(id)
}

fn own(home: &Home, replica: &Replica, start: &str) -> Result<RecordId> {
    let id = find(replica, start)?;
    let author = replica.community.get(&id).map(|r| r.author());
    ensure!(author == my_id(home)?, "that is someone else's post");
    Ok(id)
}

fn post(home: &Home, link: &CommunityLink, body: impl FnOnce(&Replica) -> Result<Body>) -> Result<()> {
    let account = my_account(home)?;
    let mut replica = open(home, link)?;
    let body = body(&replica)?;
    let seconds = replica.community.draft(&account.id(), Time::now()).effort / torboard_core::work::EFFORT_PER_SECOND;
    if seconds > 0 {
        eprintln!("solving the puzzle, about {seconds} seconds");
    }
    let record = replica.write(&account, body, Time::now())?;
    println!("{}", record.id);
    Ok(())
}

fn account(home: &Home, command: AccountCommand) -> Result<()> {
    let account = match command {
        AccountCommand::Create => {
            ensure!(home.secret("account.key")?.is_none(), "there is already an account here");
            let (account, phrase) = Account::create();
            home.save_secret("account.key", &account.secret())?;
            eprintln!("Write these 12 words down and keep them offline. Without them, a lost");
            eprintln!("computer means a lost account.\n\n  {phrase}\n");
            account
        }
        AccountCommand::Recover => {
            ensure!(home.secret("account.key")?.is_none(), "there is already an account here");
            eprint!("Type the 12 words: ");
            std::io::stderr().flush()?;
            let mut phrase = String::new();
            std::io::stdin().read_line(&mut phrase)?;
            let account = Account::recover(&phrase)?;
            home.save_secret("account.key", &account.secret())?;
            account
        }
        AccountCommand::Show => my_account(home)?,
    };
    println!("{}", account.id());
    Ok(())
}

async fn community(home: &Home, command: CommunityCommand) -> Result<()> {
    match command {
        CommunityCommand::Create { name, description, post_seconds, join_minutes, new_account_posts_per_day } => {
            let account = my_account(home)?;
            let mut nonce = [0; 16];
            getrandom::fill(&mut nonce)?;
            let genesis = Genesis {
                name,
                description,
                founder: account.id(),
                post_seconds,
                join_minutes,
                new_account_posts_per_day,
                forked_from: None,
                nonce: nonce.map(|b| format!("{b:02x}")).concat(),
            };
            if join_minutes > 0 {
                eprintln!("solving the founder's puzzle, about {join_minutes} minutes");
            }
            let replica = Replica::found(home, &account, genesis, Time::now(), &AtomicBool::new(false))?;
            println!("torboard:{}", replica.community.id);
        }
        CommunityCommand::Join { link, connect } => {
            let session = Session::start(home, my_id(home)?, &connect.options(), Role::Visitor).await?;
            let hints: Vec<_> = link.peers.iter().chain(&connect.peer).cloned().collect();
            let added = session.member.join(&link.community, &hints).await?;
            let replica = open(home, &link)?;
            println!("joined {} with {added} records", replica.community.genesis.name);
        }
        CommunityCommand::List => {
            for id in home.communities()? {
                let replica = Replica::open(home, &id, my_id(home)?)?;
                println!("{id}  {} ({} records)", replica.community.genesis.name, replica.community.len());
            }
        }
    }
    Ok(())
}

fn reference(home: &Home, command: RefCommand) -> Result<()> {
    match command {
        RefCommand::Add { community, target, label, note } => post(home, &community, |_| {
            let hints = target.peers.iter().map(ToString::to_string).collect();
            Ok(Body::Reference(Reference { community: target.community, label, note, hints, active: true }))
        }),
        RefCommand::Remove { community, target } => post(home, &community, |_| {
            let (label, note) = ("removed".into(), String::new());
            let hints = vec![];
            Ok(Body::Reference(Reference { community: target.community, label, note, hints, active: false }))
        }),
        RefCommand::List { community } => {
            for (record, reference) in open(home, &community)?.community.references() {
                println!("{}  {} (by {})", reference.community, reference.label, record.author().tag());
            }
            Ok(())
        }
    }
}

type Change = Box<dyn FnOnce(&mut Settings)>;

fn filter_command(home: &Home, command: FilterCommand) -> Result<()> {
    let (community, change): (_, Change) = match command {
        FilterCommand::Block { community, account } => (community, Box::new(move |s| _ = s.blocked.insert(account))),
        FilterCommand::Unblock { community, account } => (community, Box::new(move |s| _ = s.blocked.remove(&account))),
        FilterCommand::Follow { community, account } => (community, Box::new(move |s| _ = s.followed.insert(account))),
        FilterCommand::FollowList { community, publisher } => {
            (community, Box::new(move |s| _ = s.lists.insert(publisher)))
        }
        FilterCommand::UnfollowList { community, publisher } => {
            (community, Box::new(move |s| _ = s.lists.remove(&publisher)))
        }
        FilterCommand::PublishList { community, title, reason, accounts } => {
            let entry = |account| BlockEntry { account, reason: reason.clone(), example: None };
            let entries = accounts.into_iter().map(entry).collect();
            return post(home, &community, |_| Ok(Body::Blocklist(Blocklist { title, entries })));
        }
    };
    open(home, &community)?.change_settings(change)
}

async fn segments(home: &Home, command: SegmentCommand) -> Result<()> {
    match command {
        SegmentCommand::Seal { community } => {
            let account = my_account(home)?;
            let mut replica = open(home, &community)?;
            let Some(name) = replica.seal(Time::now())? else {
                println!("nothing new to pack");
                return Ok(());
            };
            let folder = replica.folder().clone();
            let mut infos = Vec::new();
            for segment in replica.shareable() {
                let path = folder.segment_path(segment);
                let infohash = torboard_torrent::infohash(&path).await?;
                infos.push(segment::describe(&std::fs::read(path)?, infohash)?);
            }
            replica.publish_manifest(&account, infos)?;
            println!("{}", folder.segment_path(&name).display());
            Ok(())
        }
        SegmentCommand::Fetch { community, connect, only, torrent_peer } => {
            fetch(home, &community, &connect, only, torrent_peer).await
        }
        SegmentCommand::Verify { community, file } => {
            let replica = open(home, &community)?;
            let name = file.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            let hash = segment::hash_in_name(name).context("the file name does not contain its hash")?;
            let records = segment::verify(&std::fs::read(&file)?, &hash, &replica.community)?;
            println!("good: {} signed records, nothing changed", records.len());
            Ok(())
        }
    }
}

async fn fetch(
    home: &Home,
    link: &CommunityLink,
    connect: &Connect,
    only: Option<Way>,
    torrent_peers: Vec<SocketAddr>,
) -> Result<()> {
    let id = link.community;
    let held = home.folder(&id).segments()?;
    let session = Session::start(home, my_id(home)?, &connect.options(), Role::Visitor).await?;
    let hints: Vec<_> = link.peers.iter().chain(&connect.peer).cloned().collect();
    let manifests = session.member.manifests(&id, &hints).await?;
    ensure!(!manifests.is_empty(), "nobody has published any history");
    let mut done: Vec<String> = held;
    let mut failed = BTreeSet::new();
    for (peer, manifest) in manifests {
        for info in &manifest.segments {
            let name = info.file_name();
            if done.contains(&name) {
                continue;
            }
            let start = Instant::now();
            let mut result = Err(anyhow::anyhow!("no way of downloading was allowed"));
            let mut way = "BitTorrent";
            if only != Some(Way::Direct) {
                let limit = Duration::from_secs(60 + info.bytes / 50_000);
                result = session.member.fetch_by_torrent(&id, info, torrent_peers.clone(), limit).await;
            }
            if result.is_err() && only != Some(Way::Bittorrent) {
                way = "a direct connection";
                result = session.member.fetch_directly(&id, info, peer).await;
            }
            // Someone else may list the same file and still have it.
            let adopted = match result {
                Ok(adopted) => adopted,
                Err(error) => {
                    eprintln!("{name}: could not fetch it from {peer}: {error:#}");
                    failed.insert(name);
                    continue;
                }
            };
            println!("{name}: {} records over {way} in {:.1} s", adopted.records, start.elapsed().as_secs_f64());
            if adopted.refused > 0 {
                println!("  left out {} records from accounts on a list you follow", adopted.refused);
            }
            failed.remove(&name);
            done.push(name);
        }
    }
    ensure!(failed.is_empty(), "could not fetch {} history files", failed.len());
    Ok(())
}

impl Connect {
    fn options(&self) -> torboard_engine::Connect {
        torboard_engine::Connect {
            peers: self.peer.clone(),
            dht: !self.no_dht,
            local: !self.no_local,
            only_device: self.only_device.clone(),
            offline: false,
        }
    }
}

/// The same keys as the app's.
fn release_keys() -> Vec<String> {
    let keys = include_str!("../../../app/src-tauri/update-keys.txt");
    keys.lines().map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned).collect()
}

/// Fetches the newest version of the app for every kind of computer from
/// members who have it, so that others find it here at any hour.
async fn collect_installers(member: Arc<Member>, shelf: Arc<Shelf>) {
    loop {
        tokio::time::sleep(COLLECT_EVERY).await;
        let Some(release) = shelf.newest() else { continue };
        let here = shelf.packages();
        for platform in release.packages.keys().filter(|p| !here.contains(p)) {
            let Ok(installer) = member.fetch_installer(&release, platform).await else { continue };
            match tokio::task::block_in_place(|| shelf.keep(&release, platform, &installer)) {
                Ok(()) => tracing::info!(version = %release.version, platform, "keeps an installer for others"),
                Err(error) => tracing::warn!(%error, platform, "could not keep an installer"),
            }
        }
    }
}

/// Computers that are always on know each other, so that members who turned to
/// different ones still meet.
async fn stay_with_the_others(member: Arc<Member>) {
    let network = member.network();
    loop {
        let connected: Vec<_> = network.connections().await.iter().map(|c| c.peer.to_string()).collect();
        let me = network.me().to_string();
        for address in always_on() {
            let name = address.to_string();
            if !name.ends_with(&me) && !connected.iter().any(|peer| name.ends_with(peer)) {
                _ = network.dial(address).await;
            }
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

async fn run(home: &Home, connect: &Connect, role: Role) -> Result<()> {
    let announce = match &role {
        Role::Resident { port, public, .. } if !public.is_empty() && *port != 0 => Some(*port),
        _ => None,
    };
    let Session { member, incoming } = Session::start(home, my_id(home)?, &connect.options(), role).await?;
    if let Some(port) = member.torrents().and_then(|t| t.port()) {
        println!("sharing history over BitTorrent on port {port}");
    }
    let shelf = Arc::new(Shelf::open(home.path().join("updates"), release_keys()));
    member.pass_on_releases(shelf.clone());
    if announce.is_some() {
        tokio::spawn(collect_installers(member.clone(), shelf));
        tokio::spawn(stay_with_the_others(member.clone()));
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    for address in member.network().addresses().await {
        println!("reachable at {address}");
    }
    let entering = member.clone();
    tokio::spawn(async move { entering.enter(announce).await });
    tokio::select! {
        _ = member.clone().run(incoming) => {}
        _ = tokio::signal::ctrl_c() => {}
    }
    if let Some(torrents) = member.torrents() {
        torrents.stop().await;
    }
    Ok(())
}
