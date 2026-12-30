//! One computer that asks for far too much must not hold up another. Uses
//! several loopback addresses, which only Linux has ready.
#![cfg(target_os = "linux")]

use futures::future::join_all;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::mpsc;
use torboard_core::{Account, Time, record::Genesis};
use torboard_engine::{Member, Replica, member::Timing};
use torboard_net::{Incoming, Network, Options, Protocol};
use torboard_store::Home;

fn start(number: u8) -> (Network, mpsc::Receiver<Incoming>) {
    let listen = vec![format!("/ip4/127.0.0.{number}/udp/0/quic-v1").parse().unwrap()];
    let options = Options { key: [number; 32], listen, public: vec![], local_discovery: false, device: None };
    Network::start(options).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_flood_from_one_computer_leaves_room_for_others() {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::open(dir.path()).unwrap();
    let account = Account::create().0;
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
    let community = Replica::found(&home, &account, genesis, Time::now(), &false.into()).unwrap().community.id;
    let (network, incoming) = start(1);
    let member = Arc::new(Member::new(home, None, network, None, Timing::default()));
    member.load().await.unwrap();
    tokio::spawn(member.clone().run(incoming));
    let address = loop {
        match member.network().addresses().await.pop() {
            Some(address) => break address,
            None => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    };

    let (flooder, _incoming_1) = start(2);
    let (patient, _incoming_2) = start(3);
    flooder.dial(address.clone()).await.unwrap();
    patient.dial(address).await.unwrap();
    let to = member.network().me();
    let request = format!(r#"{{"community":"{community}"}}"#).into_bytes();
    let began = Instant::now();
    let flood = (0..600).map(|_| flooder.request(to, Protocol::Card, request.clone()));
    let calm = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let asked = Instant::now();
        patient.request(to, Protocol::Card, request.clone()).await.unwrap();
        asked.elapsed()
    };
    let (flood, calm) = tokio::join!(join_all(flood), calm);
    let answered = flood.iter().filter(|answer| answer.is_ok()).count() as f64;
    let allowed = 100.0 + 20.0 * began.elapsed().as_secs_f64();
    assert!(answered >= 90.0 && answered <= allowed + 5.0, "{answered} of 600 answered, {allowed} allowed");
    assert!(calm < Duration::from_secs(1), "the other member waited {calm:?}");
}
