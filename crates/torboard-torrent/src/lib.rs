//! History segments over BitTorrent. Each segment is one ordinary torrent, so
//! any client can download it. BitTorrent's own hashes are SHA-1, so callers
//! must check the SHA-256 of whatever arrives here.

use anyhow::{Context, Result, bail, ensure};
use futures::Stream;
use librqbit::{
    AddTorrent, AddTorrentOptions, AddTorrentResponse, CreateTorrentOptions, CreateTorrentResult, DhtSessionConfig,
    ListenerMode, ListenerOptions, Session, SessionOptions, create_torrent, dht::DhtPersistenceConfig,
    spawn_utils::BlockingSpawner,
};
use std::{
    fs,
    net::{Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub struct Options {
    /// Where downloads are kept until they have been checked.
    pub downloads: PathBuf,
    /// TCP port. 0 picks a free one.
    pub port: u16,
    /// Look for other holders on the public BitTorrent network.
    pub dht: Dht,
    /// Use only this network connection, such as a VPN's.
    pub device: Option<String>,
}

#[derive(Debug, Clone)]
pub enum Dht {
    Off,
    /// The public network, entered through its well-known addresses.
    Public,
    /// Entered through these addresses instead.
    Through(Vec<String>),
}

/// Every reachable TorBoard peer is listed under this infohash, so that a new
/// install finds a first peer without any TorBoard server. It is the SHA-1 of
/// "torboard/1/entry".
pub const ENTRY_INFOHASH: &str = "fcdab893326224c457ded1b89679736b0083cd62";

pub struct Torrents {
    session: Arc<Session>,
    downloads: PathBuf,
}

/// What a caller already knows about a file from a manifest.
pub struct Wanted<'a> {
    pub infohash: &'a str,
    pub name: &'a str,
    pub bytes: u64,
}

impl Torrents {
    pub async fn start(options: Options) -> Result<Self> {
        fs::create_dir_all(&options.downloads)?;
        // The default is one file per user, which two members on one computer
        // would fight over.
        let config_filename = Some(options.downloads.join("dht.json"));
        let persistence = Some(DhtPersistenceConfig { config_filename, ..Default::default() });
        let session = Session::new_with_opts(
            options.downloads.clone(),
            SessionOptions {
                dht: match options.dht {
                    Dht::Off => None,
                    Dht::Public => Some(DhtSessionConfig { persistence, ..Default::default() }),
                    Dht::Through(addresses) => {
                        Some(DhtSessionConfig { bootstrap_addrs: Some(addresses), persistence, port: None })
                    }
                },
                bind_device_name: options.device,
                disable_trackers: true,
                disable_local_service_discovery: true,
                listen: Some(ListenerOptions {
                    mode: ListenerMode::TcpOnly,
                    listen_addr: (Ipv4Addr::UNSPECIFIED, options.port).into(),
                    ipv4_only: true,
                    ..Default::default()
                }),
                ipv4_only: true,
                ..Default::default()
            },
        )
        .await?;
        Ok(Self { session, downloads: options.downloads })
    }

    pub fn port(&self) -> Option<u16> {
        self.session.listen_addr().map(|a| a.port())
    }

    /// Looks for TorBoard peers on the BitTorrent network. Gives `announce` as
    /// this peer's own port, if it can be reached from outside.
    pub fn entry_points(&self, announce: Option<u16>) -> Option<impl Stream<Item = SocketAddr> + Send + use<>> {
        let infohash = ENTRY_INFOHASH.parse().expect("40 hex digits");
        Some(self.session.get_dht()?.get_peers(infohash, announce))
    }

    /// Shares a file that is already in place. Returns its infohash.
    pub async fn share(&self, path: &Path) -> Result<String> {
        let torrent = describe(path).await?;
        let folder = path.parent().context("a file has a folder")?.to_string_lossy().into_owned();
        let options = AddTorrentOptions { overwrite: true, output_folder: Some(folder), ..Default::default() };
        let added = self.session.add_torrent(AddTorrent::from_bytes(torrent.as_bytes()?), Some(options)).await?;
        added.into_handle().context("the torrent was not added")?.wait_until_initialized().await?;
        Ok(torrent.info_hash().as_string())
    }

    /// Downloads a file, trying `peers` first. The result still has to be
    /// checked, and stays in the downloads folder until [`Self::forget`].
    pub async fn fetch(&self, wanted: Wanted<'_>, peers: Vec<SocketAddr>, limit: Duration) -> Result<PathBuf> {
        tokio::time::timeout(limit, self.fetch_inner(&wanted, peers)).await.context("nobody sent it in time")?
    }

    async fn fetch_inner(&self, wanted: &Wanted<'_>, peers: Vec<SocketAddr>) -> Result<PathBuf> {
        let magnet = format!("magnet:?xt=urn:btih:{}", wanted.infohash);
        let look = AddTorrentOptions { list_only: true, initial_peers: Some(peers.clone()), ..Default::default() };
        let AddTorrentResponse::ListOnly(found) =
            self.session.add_torrent(AddTorrent::from_url(magnet), Some(look)).await?
        else {
            bail!("the torrent was started too early");
        };
        // Whoever made the torrent chose its contents, so look before saving.
        let files: Vec<_> = found.info.iter_file_details().collect();
        ensure!(files.len() == 1, "expected one file, found {}", files.len());
        let name = files[0].filename.to_string();
        ensure!(name == wanted.name, "expected {}, found {name}", wanted.name);
        ensure!(files[0].len == wanted.bytes, "expected {} bytes, found {}", wanted.bytes, files[0].len);

        let folder = self.downloads.join(wanted.infohash);
        let options = AddTorrentOptions {
            overwrite: true,
            output_folder: Some(folder.to_string_lossy().into_owned()),
            initial_peers: Some(peers),
            ..Default::default()
        };
        let added = self.session.add_torrent(AddTorrent::from_bytes(found.torrent_bytes), Some(options)).await?;
        added.into_handle().context("the torrent was not added")?.wait_until_completed().await?;
        Ok(folder.join(name))
    }

    /// Stops sharing a file and leaves it where it is.
    pub async fn unshare(&self, infohash: &str) -> Result<()> {
        self.session.delete(infohash.try_into()?, false).await
    }

    /// Stops a download and deletes its files from the downloads folder.
    pub async fn forget(&self, infohash: &str) -> Result<()> {
        self.session.delete(infohash.try_into()?, true).await?;
        _ = fs::remove_dir(self.downloads.join(infohash));
        Ok(())
    }

    pub async fn stop(&self) {
        self.session.stop().await;
    }
}

/// The infohash everyone gets for this file, so that members who seal the same
/// records share one swarm.
pub async fn infohash(path: &Path) -> Result<String> {
    Ok(describe(path).await?.info_hash().as_string())
}

async fn describe(path: &Path) -> Result<CreateTorrentResult> {
    // Part of the format: another piece length gives another infohash.
    let piece_length = if fs::metadata(path)?.len() <= 128 << 20 { 256 << 10 } else { 1 << 20 };
    let options = CreateTorrentOptions { piece_length: Some(piece_length), ..Default::default() };
    create_torrent(path, options, &BlockingSpawner::new(1)).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::StreamExt;
    use librqbit::dht::{DhtConfig, DhtState, Id20};

    #[tokio::test(flavor = "multi_thread")]
    async fn a_file_travels_between_two_members() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.jsonl");
        let contents = "{\"text\":\"hello\"}\n".repeat(60_000);
        fs::write(&path, &contents).unwrap();
        let start = |name: &str| {
            Torrents::start(Options { downloads: dir.path().join(name), port: 0, dht: Dht::Off, device: None })
        };
        let (a, b) = (start("a").await.unwrap(), start("b").await.unwrap());
        let infohash = a.share(&path).await.unwrap();
        assert_eq!(infohash, super::infohash(&path).await.unwrap());

        let peer = || vec![SocketAddr::from((Ipv4Addr::LOCALHOST, a.port().unwrap()))];
        let wanted = |bytes| Wanted { infohash: &infohash, name: "a.jsonl", bytes };
        let limit = Duration::from_secs(20);
        assert!(b.fetch(wanted(5), peer(), limit).await.unwrap_err().to_string().contains("expected 5 bytes"));
        let got = b.fetch(wanted(contents.len() as u64), peer(), limit).await.unwrap();
        assert_eq!(fs::read_to_string(&got).unwrap(), contents);
        b.forget(&infohash).await.unwrap();
        assert!(!got.exists());
        a.unshare(&infohash).await.unwrap();
        assert!(path.exists());
        assert!(b.fetch(wanted(contents.len() as u64), peer(), Duration::from_secs(2)).await.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_newcomer_finds_an_entry_point() {
        let dir = tempfile::tempdir().unwrap();
        let start =
            |name: &str, dht| Torrents::start(Options { downloads: dir.path().join(name), port: 0, dht, device: None });
        // A private stand-in for the public network. Everyone enters through one
        // node, which knows a second. Nodes store only what is close to their
        // own ID, so the second sits next to the entry infohash.
        let node = |peer_id: Id20, routing_table| DhtConfig {
            peer_id: Some(peer_id),
            routing_table,
            bootstrap_addrs: Some(vec!["127.0.0.1:1".into()]),
            listen_addr: Some((Ipv4Addr::LOCALHOST, 0).into()),
            ..Default::default()
        };
        let mut near: Id20 = ENTRY_INFOHASH.parse().unwrap();
        near.0[19] ^= 1;
        let keeper = DhtState::with_config(node(near, None)).await.unwrap();
        let entry_id = Id20::new([1; 20]);
        let mut table = keeper.with_routing_tables(|v4, _| v4.clone());
        table.add_node(near, keeper.listen_addr());
        let entry = DhtState::with_config(node(entry_id, Some(table))).await.unwrap();
        let through = Dht::Through(vec![entry.listen_addr().to_string()]);
        let (member, newcomer) = (start("m", through.clone()).await.unwrap(), start("n", through).await.unwrap());
        let _announcing = tokio::spawn(member.entry_points(Some(4321)).unwrap().for_each(|_| async {}));
        let found = async {
            loop {
                let mut found = Box::pin(newcomer.entry_points(None).unwrap());
                if let Ok(Some(address)) = tokio::time::timeout(Duration::from_secs(2), found.next()).await {
                    return address;
                }
            }
        };
        let found = tokio::time::timeout(Duration::from_secs(45), found).await.unwrap();
        assert_eq!(found, "127.0.0.1:4321".parse().unwrap());
    }
}
