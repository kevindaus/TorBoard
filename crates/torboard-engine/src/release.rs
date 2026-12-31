//! New versions of TorBoard that members pass on to each other, so that
//! updates go on when GitHub is gone or must not be asked.
//!
//! Only the project's signature counts, never who sent something. Whoever has
//! that key decides what runs on everyone's computer, so everything a member
//! sends is checked before it is stored, shown or passed on.

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use minisign_verify::{PublicKey, Signature};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard},
};
use torboard_core::{RecordId, id::sha256};

/// Installers travel in pieces of this size, each with its own hash. A false
/// piece is noticed at once, and any member can send the next one.
pub const PIECE: usize = 1024 * 1024;
const MAX_TEXT: usize = 256 * 1024;
const MAX_PACKAGE: u64 = 1024 * 1024 * 1024;
const NOTICE: &str = "release.json";

/// What the project's key signed: the text of a release, as JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Signed {
    pub text: String,
    pub signature: String,
}

/// An installer. `app/release.mjs` writes these.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Package {
    pub signature: String,
    pub bytes: u64,
    /// SHA-256 of each piece.
    pub pieces: Vec<RecordId>,
}

#[derive(Debug, Deserialize)]
struct Text {
    version: Version,
    #[serde(default)]
    notes: String,
    /// By operating system, processor and kind of installer.
    platforms: BTreeMap<String, Package>,
}

/// A release that the project's key signed.
#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub signed: Signed,
    pub version: Version,
    pub notes: String,
    pub packages: BTreeMap<String, Package>,
}

/// Checks a signature made by `tauri signer sign` against each key.
fn signed_by_us(keys: &[String], bytes: &[u8], signature: &str) -> Result<()> {
    let decode = |text: &str| -> Result<String> { Ok(String::from_utf8(BASE64_STANDARD.decode(text.trim())?)?) };
    let signature = decode(signature).and_then(|text| Ok(Signature::decode(&text)?)).context("damaged signature")?;
    let fits = |key: &String| -> Result<()> { Ok(PublicKey::decode(&decode(key)?)?.verify(bytes, &signature, false)?) };
    ensure!(keys.iter().any(|key| fits(key).is_ok()), "not signed with TorBoard's key");
    Ok(())
}

impl Release {
    pub fn open(signed: Signed, keys: &[String]) -> Result<Self> {
        ensure!(signed.text.len() <= MAX_TEXT, "the release's text is too long");
        signed_by_us(keys, signed.text.as_bytes(), &signed.signature)?;
        let text: Text = serde_json::from_str(&signed.text).context("cannot read the release")?;
        for (name, package) in &text.platforms {
            let fits = package.bytes.div_ceil(PIECE as u64) == package.pieces.len() as u64;
            ensure!(fits && (1..=MAX_PACKAGE).contains(&package.bytes), "the pieces of {name} do not fit its size");
        }
        Ok(Self { signed, version: text.version, notes: text.notes, packages: text.platforms })
    }

    pub fn package(&self, platform: &str) -> Result<&Package> {
        self.packages.get(platform).with_context(|| format!("version {} has nothing for {platform}", self.version))
    }
}

impl Package {
    pub fn check(&self, piece: usize, bytes: &[u8]) -> Result<()> {
        let expected = self.pieces.get(piece).context("no such piece")?;
        ensure!(sha256(bytes) == *expected, "piece {piece} of the installer is false or damaged");
        Ok(())
    }

    /// Whether these are the whole installer.
    fn is(&self, bytes: &[u8]) -> bool {
        bytes.len() as u64 == self.bytes
            && bytes.chunks(PIECE).enumerate().all(|(n, piece)| self.check(n, piece).is_ok())
    }
}

#[derive(Default)]
struct Held {
    release: Option<Arc<Release>>,
    /// The platforms whose installers for that release are here.
    packages: Vec<String>,
}

/// The newest release that this computer knows, and its installer once it has
/// been downloaded.
pub struct Shelf {
    folder: PathBuf,
    keys: Vec<String>,
    held: Mutex<Held>,
}

fn file_name(version: &Version, platform: &str) -> String {
    format!("{version}_{platform}")
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let unfinished = path.with_added_extension("part");
    let mut file = File::create(&unfinished)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    Ok(fs::rename(unfinished, path)?)
}

impl Shelf {
    /// `keys` are the public keys that may sign a release.
    pub fn open(folder: PathBuf, keys: Vec<String>) -> Self {
        let shelf = Self { folder, keys, held: Mutex::default() };
        if let Err(error) = shelf.load() {
            tracing::warn!(%error, "ignoring the stored release");
        }
        shelf
    }

    fn load(&self) -> Result<()> {
        let bytes = match fs::read(self.folder.join(NOTICE)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        let release = Release::open(serde_json::from_slice(&bytes)?, &self.keys)?;
        let is_here = |(platform, package): (&String, &Package)| {
            let file = fs::metadata(self.folder.join(file_name(&release.version, platform)));
            file.is_ok_and(|f| f.len() == package.bytes).then(|| platform.clone())
        };
        let packages = release.packages.iter().filter_map(is_here).collect();
        *self.held() = Held { release: Some(Arc::new(release)), packages };
        Ok(())
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn newest(&self) -> Option<Arc<Release>> {
        self.held().release.clone()
    }

    /// The platforms whose installers this computer can pass on.
    pub fn packages(&self) -> Vec<String> {
        self.held().packages.clone()
    }

    /// Keeps a release if it is properly signed and newer than the one here.
    pub fn offer(&self, signed: Signed) -> Result<bool> {
        let release = Release::open(signed, &self.keys)?;
        let mut held = self.held();
        if held.release.as_ref().is_some_and(|r| r.version >= release.version) {
            return Ok(false);
        }
        fs::create_dir_all(&self.folder)?;
        write(&self.folder.join(NOTICE), &serde_json::to_vec(&release.signed)?)?;
        // Installers of older versions are of no more use to anybody.
        for file in fs::read_dir(&self.folder)?.flatten().filter(|f| f.file_name() != NOTICE) {
            if let Err(error) = fs::remove_file(file.path()) {
                tracing::warn!(%error, "could not remove an old installer");
            }
        }
        tracing::info!(version = %release.version, "heard of a new version");
        *held = Held { release: Some(Arc::new(release)), packages: Vec::new() };
        Ok(true)
    }

    /// Keeps an installer of the newest release, to pass it on.
    pub fn keep(&self, release: &Release, platform: &str, bytes: &[u8]) -> Result<()> {
        ensure!(release.package(platform)?.is(bytes), "the installer is false or damaged");
        let mut held = self.held();
        if held.release.as_ref().is_some_and(|r| r.version == release.version) {
            write(&self.folder.join(file_name(&release.version, platform)), bytes)?;
            if !held.packages.iter().any(|p| p == platform) {
                held.packages.push(platform.to_owned());
            }
        }
        Ok(())
    }

    /// The stored installer, unless it is missing or was damaged since.
    pub fn stored(&self, release: &Release, platform: &str) -> Option<Vec<u8>> {
        let bytes = fs::read(self.folder.join(file_name(&release.version, platform))).ok()?;
        release.packages.get(platform)?.is(&bytes).then_some(bytes)
    }

    /// One piece of a stored installer. Only names that this computer already
    /// knows lead to a file.
    pub fn piece(&self, version: &Version, platform: &str, piece: usize) -> Result<Vec<u8>> {
        let held = self.held();
        let release = held.release.as_ref().filter(|r| r.version == *version).context("not that version")?;
        if !held.packages.iter().any(|p| p == platform) {
            bail!("no such installer here");
        }
        ensure!(piece < release.package(platform)?.pieces.len(), "no such piece");
        let path = self.folder.join(file_name(&release.version, platform));
        drop(held);
        let mut file = File::open(path)?;
        file.seek(SeekFrom::Start((piece * PIECE) as u64))?;
        let mut bytes = Vec::new();
        file.take(PIECE as u64).read_to_end(&mut bytes)?;
        Ok(bytes)
    }
}
