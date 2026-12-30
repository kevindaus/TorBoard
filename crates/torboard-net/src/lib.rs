//! Finding members and talking to them. This is the only crate that knows
//! about libp2p, so another library could replace it here.

mod codec;
mod door;
mod driver;
mod listings;

use anyhow::{Context, Result};
use libp2p::{Multiaddr, PeerId, identity::Keypair, multiaddr::Protocol as Part};
use std::{
    net::{IpAddr, Ipv6Addr, SocketAddr},
    time::Duration,
};
use tokio::sync::{mpsc, oneshot};

/// Names a member's connection. It is separate from their account.
pub type Peer = PeerId;
pub type Address = Multiaddr;

/// The address of a peer known only by its IP address and port.
pub fn address_of(peer: SocketAddr) -> Address {
    Address::from(peer.ip()).with(Part::Udp(peer.port())).with(Part::QuicV1)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Protocol {
    /// A community's founding record and top references.
    Card,
    /// Set reconciliation.
    Sync,
    /// Records, manifests and segments.
    Fetch,
}

/// Who sent something, and from where.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sender {
    pub peer: Peer,
    /// Unknown when relayed.
    pub ip: Option<IpAddr>,
}

/// One computer or home, as far as can be told from outside. Peer IDs cost
/// nothing to make, so limits go by address where there is one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    Address(IpAddr),
    Relayed(Peer),
}

impl Sender {
    pub fn source(&self) -> Source {
        self.ip.map_or(Source::Relayed(self.peer), |ip| Source::Address(home_of(ip)))
    }
}

/// An IPv6 home usually holds a whole /64 of addresses.
fn home_of(ip: IpAddr) -> IpAddr {
    match ip.to_canonical() {
        IpAddr::V6(ip) => Ipv6Addr::from_bits(ip.to_bits() >> 64 << 64).into(),
        ip => ip,
    }
}

/// Largest request, and largest answer per protocol.
pub const MAX_REQUEST: usize = 128 * 1024;
pub const MAX_CARD: usize = 1024 * 1024;
pub const MAX_SYNC: usize = 64 * 1024;
pub const MAX_FETCH: usize = 1024 * 1024 + 1024;

#[derive(Debug, Clone)]
pub struct Options {
    /// 32-byte secret for this computer's network identity.
    pub key: [u8; 32],
    pub listen: Vec<Address>,
    /// Addresses others can reach directly. Setting any makes this peer an
    /// entry point and relay for members behind home routers.
    pub public: Vec<Address>,
    /// Look for members on the same local network.
    pub local_discovery: bool,
    /// Use only this network interface, such as a VPN's, and go offline when it
    /// drops. This leaves out TCP and local discovery, which cannot be limited.
    pub device: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Pass it on to others.
    Accept,
    /// Keep quiet about it, without blaming the sender.
    Ignore,
    /// Broken or forged. Lowers the sender's score.
    Reject,
}

#[derive(Debug)]
pub enum Incoming {
    Request {
        from: Sender,
        protocol: Protocol,
        bytes: Vec<u8>,
        /// Dropping this refuses the request.
        reply: oneshot::Sender<Vec<u8>>,
    },
    /// A live message on a joined topic.
    Message {
        from: Sender,
        topic: String,
        bytes: Vec<u8>,
        verdict: oneshot::Sender<Verdict>,
    },
    Connected(Sender),
    /// A relayed connection was replaced by a direct one.
    Direct(Peer),
}

/// How a member is connected right now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connection {
    pub peer: Peer,
    pub address: Address,
    /// Empty when relayed, since the address is then the relay's.
    pub ip: Option<IpAddr>,
    pub relayed: bool,
}

enum Command {
    Dial(Address, oneshot::Sender<Result<()>>),
    Request { to: Peer, protocol: Protocol, bytes: Vec<u8>, reply: oneshot::Sender<Result<Vec<u8>>> },
    Join(String),
    Publish { topic: String, bytes: Vec<u8>, reply: oneshot::Sender<bool> },
    Advertise(Vec<u8>),
    Withdraw(Vec<u8>),
    Find(Vec<u8>, oneshot::Sender<Vec<Peer>>),
    Meet { topic: String, key: Vec<u8> },
    Connections(oneshot::Sender<Vec<Connection>>),
    Addresses(oneshot::Sender<Vec<Address>>),
    Stop(oneshot::Sender<()>),
}

/// A handle to the running network. It stops when every copy is dropped.
#[derive(Clone)]
pub struct Network {
    commands: mpsc::Sender<Command>,
    me: Peer,
}

impl Network {
    /// Must be called inside a Tokio runtime.
    pub fn start(options: Options) -> Result<(Self, mpsc::Receiver<Incoming>)> {
        let key = Keypair::ed25519_from_bytes(options.key)?;
        let me = key.public().to_peer_id();
        let (commands, command_receiver) = mpsc::channel(64);
        let (incoming_sender, incoming) = mpsc::channel(256);
        let driver = driver::Driver::new(key, options, command_receiver, incoming_sender)?;
        tokio::spawn(driver.run());
        Ok((Self { commands, me }, incoming))
    }

    pub fn me(&self) -> Peer {
        self.me
    }

    async fn ask<T>(&self, command: impl FnOnce(oneshot::Sender<T>) -> Command) -> Result<T> {
        let (sender, receiver) = oneshot::channel();
        self.commands.send(command(sender)).await.ok().context("the network has stopped")?;
        receiver.await.context("the network dropped the request")
    }

    async fn tell(&self, command: Command) {
        _ = self.commands.send(command).await;
    }

    /// Connects to an address. The peer ID at its end is optional.
    pub async fn dial(&self, address: Address) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(15), self.ask(|r| Command::Dial(address, r)))
            .await
            .context("no answer")??
    }

    /// Sends a request, connecting first if needed.
    pub async fn request(&self, to: Peer, protocol: Protocol, bytes: Vec<u8>) -> Result<Vec<u8>> {
        self.ask(|reply| Command::Request { to, protocol, bytes, reply }).await?
    }

    pub async fn join(&self, topic: String) {
        self.tell(Command::Join(topic)).await;
    }

    /// Returns whether anyone was there to receive it.
    pub async fn publish(&self, topic: String, bytes: Vec<u8>) -> bool {
        self.ask(|reply| Command::Publish { topic, bytes, reply }).await.unwrap_or(false)
    }

    /// Lists this peer under a key that others can look up.
    pub async fn advertise(&self, key: Vec<u8>) {
        self.tell(Command::Advertise(key)).await;
    }

    pub async fn withdraw(&self, key: Vec<u8>) {
        self.tell(Command::Withdraw(key)).await;
    }

    pub async fn find(&self, key: Vec<u8>) -> Vec<Peer> {
        self.ask(|r| Command::Find(key, r)).await.unwrap_or_default()
    }

    /// Connects to more peers listed under a key, unless enough that joined
    /// the topic are connected already.
    pub async fn meet(&self, topic: String, key: Vec<u8>) {
        self.tell(Command::Meet { topic, key }).await;
    }

    pub async fn connections(&self) -> Vec<Connection> {
        self.ask(Command::Connections).await.unwrap_or_default()
    }

    /// This peer's own addresses, including any through a relay.
    pub async fn addresses(&self) -> Vec<Address> {
        self.ask(Command::Addresses).await.unwrap_or_default()
    }

    /// Closes every connection, for all copies of this handle.
    pub async fn stop(&self) {
        _ = self.ask(Command::Stop).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_addresses_count_as_one_home() {
        let home = |ip: &str| home_of(ip.parse().unwrap());
        assert_eq!(home("2001:db8:1:2::1"), home("2001:db8:1:2:ffff::9"));
        assert_ne!(home("2001:db8:1:2::1"), home("2001:db8:1:3::1"));
        assert_eq!(home("::ffff:192.0.2.1"), home("192.0.2.1"));
        assert_ne!(home("192.0.2.1"), home("192.0.2.2"));
    }
}
