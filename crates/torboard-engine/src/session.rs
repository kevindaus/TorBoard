//! Brings a member online from the files in a folder.

use crate::{Member, member::Timing};
use anyhow::Result;
use std::{sync::Arc, time::Duration};
use tokio::sync::mpsc;
use torboard_core::{Account, AccountId};
use torboard_net::{Address, Incoming, Network, Options};
use torboard_store::Home;
use torboard_torrent::{Dht, Torrents};

/// How to reach other members.
#[derive(Debug, Clone)]
pub struct Connect {
    pub peers: Vec<Address>,
    /// Use the public BitTorrent network to find peers.
    pub dht: bool,
    /// Look for peers on the local network.
    pub local: bool,
    /// Use only this network interface, such as a VPN's (Linux only). Turns
    /// off `dht` and `local`, which would use the normal connection.
    pub only_device: Option<String>,
    /// Wait for nobody and look for nobody, so that a community can be read
    /// while `only_device` is missing.
    pub offline: bool,
}

impl Default for Connect {
    fn default() -> Self {
        Self { peers: vec![], dht: true, local: true, only_device: None, offline: false }
    }
}

/// Computers that are always on and introduce members to each other, one
/// address per line. They have no say in any community, and TorBoard works
/// without them for members who can reach each other directly.
const ALWAYS_ON: &str = include_str!("../always-on.txt");

pub fn always_on() -> Vec<Address> {
    let lines = ALWAYS_ON.lines().map(str::trim).filter(|line| !line.is_empty());
    lines.map(|line| line.parse().expect("always-on.txt holds addresses")).collect()
}

pub enum Role {
    /// Online only for one command, under a throwaway network identity.
    Visitor,
    Resident {
        port: u16,
        public: Vec<Address>,
        sync_every: Duration,
        torrent_port: u16,
    },
}

/// A member that is online. Pass `incoming` to [`Member::run`] to take part.
pub struct Session {
    pub member: Arc<Member>,
    pub incoming: mpsc::Receiver<Incoming>,
}

/// The account of the command-line tool, which keeps its key in a file.
pub fn my_id(home: &Home) -> Result<Option<AccountId>> {
    Ok(home.secret("account.key")?.map(|s| Account::from_secret(&s).id()))
}

impl Session {
    pub async fn start(home: &Home, me: Option<AccountId>, connect: &Connect, role: Role) -> Result<Self> {
        let mut key: [u8; 32] = rand::random();
        let (port, public, torrent_port, timing) = match role {
            Role::Visitor => (0, vec![], 0, Timing::default()),
            Role::Resident { port, public, sync_every, torrent_port } => {
                // One identity for both would let others link the VPN's address
                // to the usual one.
                let name = if connect.only_device.is_some() { "network-vpn.key" } else { "network.key" };
                match home.secret(name)? {
                    Some(saved) => key = saved,
                    None => home.save_secret(name, &key)?,
                }
                (port, public, torrent_port, Timing { sync_every, ..Default::default() })
            }
        };
        let mut listen = vec![format!("/ip4/0.0.0.0/udp/{port}/quic-v1")];
        if connect.offline {
            listen.clear();
        } else if connect.only_device.is_none() {
            listen.push(format!("/ip4/0.0.0.0/tcp/{port}"));
        }
        let options = Options {
            key,
            listen: listen.iter().map(|a| a.parse()).collect::<Result<_, _>>()?,
            public,
            local_discovery: connect.local && !connect.offline,
            device: connect.only_device.clone(),
        };
        let (network, incoming) = Network::start(options)?;
        // The BitTorrent library cannot keep to one device on Windows. History
        // then comes from members directly.
        let torrents = if connect.offline || (cfg!(windows) && connect.only_device.is_some()) {
            None
        } else {
            let options = torboard_torrent::Options {
                downloads: home.path().join("downloads"),
                port: torrent_port,
                // The public network is entered by looking up names, and those
                // lookups go through the operating system.
                dht: if connect.dht && connect.only_device.is_none() { Dht::Public } else { Dht::Off },
                device: connect.only_device.clone(),
            };
            Some(Torrents::start(options).await?)
        };
        let member = Arc::new(Member::new(home.clone(), me, network, torrents, timing));
        member.load().await?;
        for peer in &connect.peers {
            if let Err(error) = member.network().dial(peer.clone()).await {
                tracing::warn!(%peer, %error, "could not connect");
            }
        }
        Ok(Self { member, incoming })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_always_on_computers_have_a_name_that_others_cannot_take() {
        for address in super::always_on() {
            assert!(address.to_string().contains("/p2p/"), "{address}");
        }
    }
}
