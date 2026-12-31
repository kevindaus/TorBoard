//! New versions of TorBoard that travel from member to member.

use base64::{Engine as _, prelude::BASE64_STANDARD};
use minisign::KeyPair;
use std::{io::Cursor, sync::Arc, time::Duration};
use tempfile::TempDir;
use torboard_core::id::sha256;
use torboard_engine::{
    Member,
    member::Timing,
    release::{PIECE, Release, Shelf, Signed},
};
use torboard_net::{Address, Network, Options, Protocol};
use torboard_store::Home;

const LINUX: &str = "linux-x86_64-deb";

struct Key(KeyPair);

impl Key {
    fn new() -> Self {
        Self(KeyPair::generate_unencrypted_keypair().unwrap())
    }

    fn public(&self) -> String {
        BASE64_STANDARD.encode(self.0.pk.to_box().unwrap().into_string())
    }

    fn sign(&self, bytes: &[u8], version: &str) -> String {
        let comment = format!("timestamp:1\tfile:f\tversion:{version}");
        let signature = minisign::sign(Some(&self.0.pk), &self.0.sk, Cursor::new(bytes), Some(&comment), None);
        BASE64_STANDARD.encode(signature.unwrap().into_string())
    }

    /// What `app/release.mjs` makes.
    fn release(&self, version: &str, installer: &[u8]) -> Signed {
        let pieces: Vec<_> = installer.chunks(PIECE).map(sha256).collect();
        let text = serde_json::json!({
            "version": version,
            "notes": "Printing",
            "platforms": { LINUX: {
                "url": "https://example.com/f",
                "signature": self.sign(installer, version),
                "bytes": installer.len(),
                "pieces": pieces,
            } },
        });
        let text = text.to_string();
        Signed { signature: self.sign(text.as_bytes(), version), text }
    }
}

fn installer() -> Vec<u8> {
    (0..PIECE * 2 + 5000).map(|n| (n * n % 251) as u8).collect()
}

struct Computer {
    dir: TempDir,
    shelf: Arc<Shelf>,
    member: Arc<Member>,
}

async fn computer(number: u8, keys: &[&Key]) -> Computer {
    let dir = tempfile::tempdir().unwrap();
    let last = if cfg!(target_os = "linux") { number } else { 1 };
    let listen = vec![format!("/ip4/127.0.0.{last}/udp/0/quic-v1").parse().unwrap()];
    let options = Options { key: [number; 32], listen, public: vec![], local_discovery: false, device: None };
    let (network, incoming) = Network::start(options).unwrap();
    let member = Member::new(Home::open(dir.path()).unwrap(), None, network, None, Timing::default());
    let member = Arc::new(member);
    let shelf = shelf(&dir, keys);
    member.pass_on_releases(shelf.clone());
    tokio::spawn(member.clone().run(incoming));
    Computer { dir, shelf, member }
}

fn shelf(dir: &TempDir, keys: &[&Key]) -> Arc<Shelf> {
    Arc::new(Shelf::open(dir.path().join("updates"), keys.iter().map(|k| k.public()).collect()))
}

impl Computer {
    async fn address(&self) -> Address {
        loop {
            match self.member.network().addresses().await.pop() {
                Some(address) => return address,
                None => tokio::time::sleep(Duration::from_millis(20)).await,
            }
        }
    }

    async fn meet(&self, other: &Computer) {
        self.member.network().dial(other.address().await).await.unwrap();
    }

    async fn hears_of(&self, version: &str) -> Arc<Release> {
        for _ in 0..200 {
            if let Some(release) = self.shelf.newest().filter(|r| r.version.to_string() == version) {
                return release;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never heard of {version}");
    }

    /// Has the release and an installer, whatever that is worth.
    fn has(&self, signed: Signed, installer: &[u8]) {
        assert!(self.shelf.offer(signed).unwrap());
        self.shelf.keep(&self.shelf.newest().unwrap(), LINUX, installer).unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_version_travels_from_member_to_member() {
    let key = Key::new();
    let keys = [&key];
    let (a, b, c) = tokio::join!(computer(1, &keys), computer(2, &keys), computer(3, &keys));
    a.has(key.release("0.2.0", &installer()), &installer());
    b.meet(&a).await;
    let release = b.hears_of("0.2.0").await;
    assert_eq!(release.notes, "Printing");

    // B passes on the news without having the installer.
    c.meet(&b).await;
    c.hears_of("0.2.0").await;
    let error = c.member.fetch_installer(&release, LINUX).await.unwrap_err();
    assert!(error.to_string().contains("No connected member"), "{error}");

    let bytes = b.member.fetch_installer(&release, LINUX).await.unwrap();
    assert!(bytes == installer());
    b.shelf.keep(&release, LINUX, &bytes).unwrap();
    a.member.stop().await;
    assert!(c.member.fetch_installer(&release, LINUX).await.unwrap() == installer());
    assert!(c.member.fetch_installer(&release, "windows-x86_64").await.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_false_installer_is_noticed_and_fetched_from_somebody_else() {
    let key = Key::new();
    let keys = [&key];
    let (good, bad, me) = tokio::join!(computer(4, &keys), computer(5, &keys), computer(6, &keys));
    for member in [&good, &bad] {
        member.has(key.release("0.2.0", &installer()), &installer());
    }
    // As long as the real one, but with something else at the end.
    let mut other = installer();
    *other.last_mut().unwrap() ^= 1;
    let release = bad.shelf.newest().unwrap();
    std::fs::write(bad.dir.path().join("updates").join(format!("0.2.0_{LINUX}")), other).unwrap();
    assert!(bad.shelf.stored(&release, LINUX).is_none(), "damage on the own disk is noticed too");
    me.meet(&bad).await;
    me.hears_of("0.2.0").await;
    assert!(me.member.fetch_installer(&release, LINUX).await.is_err());
    me.meet(&good).await;
    for _ in 0..5 {
        assert!(me.member.fetch_installer(&release, LINUX).await.unwrap() == installer());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_release_by_somebody_else_goes_nowhere() {
    let (key, theirs) = (Key::new(), Key::new());
    let (evil, me) = (computer(7, &[&theirs]).await, computer(8, &[&key]).await);
    evil.has(theirs.release("9.0.0", b"virus"), b"virus");
    me.meet(&evil).await;
    evil.member.network().dial(me.address().await).await.unwrap();
    let peer = me.member.network().connections().await[0].peer;
    let answer = me.member.network().request(peer, Protocol::Fetch, br#"{"release":{"known":null}}"#.into()).await;
    assert!(String::from_utf8(answer.unwrap()).unwrap().contains("9.0.0"), "it does offer the false one");
    assert!(me.member.ask_for_release(8).await.is_empty(), "whoever offers that is not asked for anything else");
    assert!(me.shelf.newest().is_none());
}

#[test]
fn only_a_signed_and_newer_release_is_kept() {
    let (key, spare) = (Key::new(), Key::new());
    let dir = tempfile::tempdir().unwrap();
    let one = shelf(&dir, &[&key, &spare]);
    let new = spare.release("0.10.0", &installer());
    let changed = Signed { text: new.text.replace("Printing", "Send money"), ..new.clone() };
    assert!(one.offer(changed).is_err());
    let borrowed = Signed { signature: key.sign(b"something else", "0.10.0"), ..new.clone() };
    assert!(one.offer(borrowed).is_err());
    assert!(one.offer(new.clone()).unwrap(), "the spare key counts too");
    assert!(!one.offer(new.clone()).unwrap());
    assert!(!one.offer(key.release("0.9.0", b"old")).unwrap(), "0.9 is older than 0.10");
    let release = one.newest().unwrap();
    assert!(one.keep(&release, LINUX, b"something else").is_err());
    one.keep(&release, LINUX, &installer()).unwrap();
    assert!(one.piece(&release.version, LINUX, 3).is_err());
    assert!(one.piece(&release.version, "../../app.json", 0).is_err());

    // It is still there after a restart, until a newer one comes.
    let again = shelf(&dir, &[&key, &spare]);
    assert_eq!((again.newest(), again.packages()), (Some(release.clone()), vec![LINUX.to_owned()]));
    assert!(again.stored(&release, LINUX).unwrap() == installer());
    assert!(again.offer(key.release("1.0.0", b"new")).unwrap());
    assert!(again.packages().is_empty());
    assert_eq!(std::fs::read_dir(dir.path().join("updates")).unwrap().count(), 1);
    // A copy without keys trusts nobody.
    assert!(shelf(&dir, &[]).newest().is_none());
}
