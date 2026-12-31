//! Members that try to do harm. Each test is one attack.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use torboard_core::{
    Account, Body, RecordId, Time,
    id::sha256,
    record::{Genesis, Topic},
};
use torboard_engine::{Member, Replica, member::Timing};
use torboard_net::{Address, Incoming, Network, Options, Protocol};
use torboard_store::Home;

fn start(number: u8) -> (Network, mpsc::Receiver<Incoming>) {
    start_as([number; 32], number, vec![])
}

fn start_as(key: [u8; 32], number: u8, public: Vec<Address>) -> (Network, mpsc::Receiver<Incoming>) {
    // Each its own computer, as far as limits go. Only Linux has these ready.
    let last = if cfg!(target_os = "linux") { number } else { 1 };
    let listen = match &public[..] {
        [] => vec![format!("/ip4/127.0.0.{last}/udp/0/quic-v1").parse().unwrap()],
        known => known.to_vec(),
    };
    let options = Options { key, listen, public, local_discovery: false, device: None };
    Network::start(options).unwrap()
}

async fn address(network: &Network) -> Address {
    loop {
        match network.addresses().await.pop() {
            Some(address) => return address,
            None => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

fn topic(title: &str) -> Body {
    Body::Topic(Topic {
        nickname: "x".into(),
        main_topic: None,
        title: title.into(),
        text: "text".into(),
        files: vec![],
    })
}

struct Place {
    _dir: tempfile::TempDir,
    home: Home,
    account: Account,
    genesis: String,
    community: RecordId,
}

/// A copy of a community in a folder of its own.
fn place(genesis: Option<&str>) -> Place {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::open(dir.path()).unwrap();
    let account = Account::create().0;
    let replica = match genesis {
        Some(genesis) => Replica::join(&home, genesis, Some(account.id()), Time::now()).unwrap(),
        None => {
            let genesis = Genesis {
                name: "Test".into(),
                description: "".into(),
                founder: account.id(),
                post_seconds: 0,
                join_minutes: 0,
                new_account_posts_per_day: 3,
                forked_from: None,
                nonce: "1".into(),
            };
            Replica::found(&home, &account, genesis, Time::now(), &false.into()).unwrap()
        }
    };
    let community = replica.community.id;
    let genesis = replica.community.get(&community).unwrap().line.clone();
    Place { _dir: dir, home, account, genesis, community }
}

async fn run(place: &Place, number: u8, timing: Timing) -> Arc<Member> {
    run_on(place, start(number), timing).await
}

async fn run_on(
    place: &Place,
    (network, incoming): (Network, mpsc::Receiver<Incoming>),
    timing: Timing,
) -> Arc<Member> {
    let member = Arc::new(Member::new(place.home.clone(), Some(place.account.id()), network, None, timing));
    member.load().await.unwrap();
    tokio::spawn(member.clone().run(incoming));
    member
}

/// Claims to have thousands of records and never sends one.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_that_stalls_does_not_hold_up_the_rest() {
    let kevin = place(None);
    let patience = Duration::from_secs(3);
    let timing = Timing { sync_every: Duration::from_secs(1), patience, ..Default::default() };
    let member = run(&kevin, 1, timing).await;

    let (evil, mut asked) = start(2);
    let made_up: Vec<_> = (0..50_000u32).map(|n| (Time(1_700_000_000), sha256(&n.to_le_bytes()))).collect();
    tokio::spawn(async move {
        while let Some(event) = asked.recv().await {
            let Incoming::Request { protocol, bytes, reply, .. } = event else { continue };
            let made_up = made_up.clone();
            tokio::spawn(async move {
                if protocol == Protocol::Sync {
                    let request: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                    let question = hex::decode(request["message"].as_str().unwrap()).unwrap();
                    _ = reply.send(torboard_engine::sync::answer(&made_up, &question).unwrap());
                } else {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    _ = reply.send(Vec::new());
                }
            });
        }
    });
    evil.dial(address(member.network()).await).await.unwrap();
    while member.network().connections().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let began = Instant::now();
    let error = member.sync(&kevin.community, evil.me()).await.unwrap_err().to_string();
    assert!(error.contains("keeps this computer waiting"), "{error}");
    assert!(began.elapsed() < patience * 2, "held up for {:?}", began.elapsed());

    // Meanwhile a friend has something new, which only a comparison brings.
    let friend = place(Some(&kevin.genesis));
    let mut replica = Replica::open(&friend.home, &friend.community, Some(friend.account.id())).unwrap();
    replica.write(&friend.account, topic("Hello"), Time::now()).unwrap();
    let other = run(&friend, 3, Timing::default()).await;
    other.network().dial(address(member.network()).await).await.unwrap();
    let began = Instant::now();
    while member.read(&kevin.community, |r| r.community.len()).unwrap() < 2 {
        assert!(began.elapsed() < Duration::from_secs(10), "the friend's topic never came");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Follows more topics than anyone needs, to use up memory.
#[tokio::test(flavor = "multi_thread")]
async fn following_endless_topics_changes_nothing() {
    let kevin = place(None);
    let member = run(&kevin, 4, Timing::default()).await;
    let (evil, _asked) = start(5);
    for n in 0..3000 {
        evil.join(format!("{n}{}", "x".repeat(1000))).await;
    }
    evil.dial(address(member.network()).await).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let request = format!(r#"{{"community":"{}"}}"#, kevin.community).into_bytes();
    evil.request(member.network().me(), Protocol::Card, request).await.unwrap();
    // Deeply nested, cut short, and empty.
    for protocol in [Protocol::Card, Protocol::Sync, Protocol::Fetch] {
        for bytes in [b"[".repeat(100_000), b"{\"community\":\"".to_vec(), vec![], vec![0xff; 100_000]] {
            // A refusal looks like an empty answer.
            assert!(evil.request(member.network().me(), protocol, bytes).await.is_ok_and(|answer| answer.is_empty()));
        }
    }
    assert_eq!(member.communities().len(), 1);
}

/// Sends one new record after another, all of them valid.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn a_flood_of_posts_leaves_room_for_others() {
    let kevin = place(None);
    let member = run(&kevin, 6, Timing::default()).await;
    let at = address(member.network()).await;
    let (evil, friend) = (place(Some(&kevin.genesis)), place(Some(&kevin.genesis)));
    let mut flood = Replica::open(&evil.home, &evil.community, Some(evil.account.id())).unwrap();
    // This community asks for no puzzle, so posts cost nothing.
    let mut spam = |n| flood.write(&evil.account, topic(&format!("spam {n}")), Time::now()).unwrap().line.clone();
    let lines: Vec<_> = (0..1500).map(&mut spam).collect();
    let (network, _asked) = start(7);
    let live = format!("torboard/1/{}", kevin.community);
    network.join(live.clone()).await;
    network.dial(at.clone()).await.unwrap();
    let flooding = tokio::spawn(async move {
        // Nobody listens until both sides have said what they follow.
        while !network.publish(live.clone(), lines[0].clone().into_bytes()).await {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        for line in &lines[1..] {
            _ = network.publish(live.clone(), line.clone().into_bytes()).await;
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(member.communities()[0].topics > 10, "the flood did not arrive");

    let other = run(&friend, 8, Timing::default()).await;
    other.network().dial(at).await.unwrap();
    while other.network().connections().await.is_empty() {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let mut replica = Replica::open(&friend.home, &friend.community, Some(friend.account.id())).unwrap();
    let id = replica.write(&friend.account, topic("Hello"), Time::now()).unwrap().id;
    let began = Instant::now();
    while member.read(&kevin.community, |r| r.community.get(&id).is_none()).unwrap() {
        assert!(began.elapsed() < Duration::from_secs(15), "the friend's topic never came");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let spam = member.communities()[0].topics;
    println!("came after {:?}, among {spam}", began.elapsed());
    assert!(!flooding.is_finished() && spam < 600, "{spam} came through");
    flooding.abort();
}

/// Many names, all listed as members of a community, that never answer.
#[cfg(target_os = "linux")]
#[tokio::test(flavor = "multi_thread")]
async fn false_members_do_not_hide_the_real_ones() {
    // Holds the listings, and is not a member itself.
    let at: Address = "/ip4/127.0.0.20/udp/47120/quic-v1".parse().unwrap();
    let nobody = place(None);
    let _hub = run_on(&nobody, start_as([20; 32], 20, vec![at.clone()]), Timing::default()).await;

    let kevin = place(None);
    let key = torboard_core::id::hash("torboard/1/members", &kevin.community.0).to_vec();
    let mut false_members = Vec::new();
    for n in 0..30u8 {
        let mut secret = [21; 32];
        secret[0] = n;
        // From two homes, and always one that can be reached.
        let home = 21 + n % 2;
        let public = format!("/ip4/127.0.0.{home}/udp/{}/quic-v1", 47130 + u16::from(n)).parse().unwrap();
        let (network, mut asked) = start_as(secret, home, vec![public]);
        tokio::spawn(async move {
            let mut kept = Vec::new();
            while let Some(event) = asked.recv().await {
                kept.push(event);
            }
        });
        network.dial(at.clone()).await.unwrap();
        network.advertise(key.clone()).await;
        false_members.push(network);
    }
    tokio::time::sleep(Duration::from_secs(4)).await;
    let (looking, _) = start(24);
    looking.dial(at.clone()).await.unwrap();
    // Until both have said what they can do.
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert!(looking.find(key).await.len() >= 15, "the false listings did not arrive");

    let real = "/ip4/127.0.0.23/udp/47123/quic-v1".parse().unwrap();
    let member = run_on(&kevin, start_as([23; 32], 23, vec![real]), Timing::default()).await;
    member.network().dial(at.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(5)).await;

    let friend = place(None);
    let newcomer = run(&friend, 25, Timing::default()).await;
    newcomer.network().dial(at.clone()).await.unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;
    let began = Instant::now();
    newcomer.join(&kevin.community, &[at]).await.unwrap();
    println!("joined after {:?}", began.elapsed());
    assert!(began.elapsed() < Duration::from_secs(8), "took {:?}", began.elapsed());
    assert_eq!(newcomer.read(&kevin.community, |r| r.community.len()).unwrap(), 1);
}
