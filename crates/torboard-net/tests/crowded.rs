//! Many computers together must not take every place, so that nobody else can
//! connect. Uses several loopback addresses, which only Linux has ready.
#![cfg(target_os = "linux")]

use std::time::Duration;
use torboard_net::{Address, Network, Options, Peer};

fn start(id: u16, home: u8) -> Network {
    let mut key = [1; 32];
    key[..2].copy_from_slice(&id.to_le_bytes());
    let listen = ["udp/0/quic-v1", "tcp/0"].map(|way| format!("/ip4/127.0.0.{home}/{way}").parse().unwrap()).into();
    let options = Options { key, listen, public: vec![], local_discovery: false, device: None };
    let (network, mut incoming) = Network::start(options).unwrap();
    tokio::spawn(async move { while incoming.recv().await.is_some() {} });
    network
}

async fn address(network: &Network, way: &str) -> Address {
    loop {
        match network.addresses().await.into_iter().find(|a| a.to_string().contains(way)) {
            Some(address) => return address,
            None => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

async fn knows(network: &Network, peer: Peer) -> bool {
    network.connections().await.iter().any(|c| c.peer == peer)
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crowd_leaves_a_place_for_others() {
    let member = start(0, 1);
    let at = address(&member, "udp").await;
    let mut crowd = Vec::new();
    for id in 0..320u16 {
        let one = start(id + 1, 10 + (id / 16) as u8);
        address(&one, "udp").await;
        _ = one.dial(at.clone()).await;
        crowd.push(one);
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let taken = member.connections().await.len();
    let first = crowd[0].me();
    assert!(taken > 150, "only {taken} connections");
    for n in 0..5 {
        let friend = start(1000 + n, 100 + n as u8);
        address(&friend, "udp").await;
        _ = friend.dial(at.clone()).await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(knows(&member, friend.me()).await, "no place for friend {n}, {taken} were taken");
        crowd.push(friend);
    }
    assert!(knows(&member, first).await, "somebody who was there for long had to go");
}

/// Connections that are opened and then stay silent.
#[tokio::test(flavor = "multi_thread")]
async fn unfinished_connections_keep_nobody_out() {
    let member = start(2000, 1);
    let at = address(&member, "tcp").await;
    let port = at.to_string().split('/').nth(4).unwrap().parse::<u16>().unwrap();
    let mut silent = Vec::new();
    for _ in 0..300 {
        let socket = tokio::net::TcpSocket::new_v4().unwrap();
        socket.bind("127.0.0.50:0".parse().unwrap()).unwrap();
        silent.push(socket.connect(([127, 0, 0, 1], port).into()).await.unwrap());
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let friend = start(2001, 100);
    address(&friend, "tcp").await;
    let began = std::time::Instant::now();
    _ = friend.dial(at).await;
    // The member may notice a moment later than the friend.
    while !knows(&member, friend.me()).await {
        assert!(began.elapsed() < Duration::from_secs(3), "kept out");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    drop(silent);
}
