//! Alone in its file, because it counts the sockets of the whole process.
#![cfg(target_os = "linux")]

use std::{collections::HashSet, fs, time::Duration};
use torboard_net::{Network, Options};

fn udp_sockets() -> usize {
    let mine: HashSet<_> = fs::read_dir("/proc/self/fd")
        .unwrap()
        .filter_map(|f| fs::read_link(f.ok()?.path()).ok()?.to_str().map(str::to_owned))
        .collect();
    fs::read_to_string("/proc/self/net/udp")
        .unwrap()
        .lines()
        .skip(1)
        .filter(|line| {
            let inode = line.split_whitespace().nth(9).unwrap();
            mine.contains(&format!("socket:[{inode}]"))
        })
        .count()
}

async fn until(what: &str, done: impl Fn(usize) -> bool) {
    for _ in 0..200 {
        if done(udp_sockets()) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}: {} sockets open", udp_sockets());
}

/// Otherwise the usual address stays in use after switching to a VPN.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_stays_open_after_stopping() {
    let options = Options {
        key: [7; 32],
        listen: vec!["/ip4/0.0.0.0/udp/0/quic-v1".parse().unwrap()],
        public: vec![],
        local_discovery: true,
        device: None,
    };
    let (network, _incoming) = Network::start(options).unwrap();
    // One to listen, and two to find others on the local network.
    until("starting", |open| open >= 3).await;
    network.stop().await;
    until("stopping", |open| open == 0).await;
}
