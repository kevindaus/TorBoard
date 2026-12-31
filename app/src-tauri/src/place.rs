//! Which folder holds the owner's data, and moving it to another.
//!
//! The usual folder can hold a note, `place.json`, that names another one. The
//! data is copied there and compared first. The old copy is deleted only after
//! the app has started from the new one.

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufReader, ErrorKind, Read},
    path::{Component, Path, PathBuf},
};

/// Everything TorBoard keeps. The usual folder also holds files of the window's
/// browser, which stay there.
const OURS: &[&str] = &[
    "account.key",
    "account.words",
    "network.key",
    "network-vpn.key",
    "app.json",
    "following.json",
    "peers.json",
    "writing.json",
    "communities",
    "updates",
];
/// Marks a chosen folder. When it is missing, so is the drive it was on.
const MARK: &str = "About this folder.txt";
const ABOUT: &str = "TorBoard keeps its data here: your settings and your copy of each community.\n\
    To move it, use Settings in TorBoard. Do not share this folder. It can hold secret keys.\n";
/// Made inside a folder that holds other things.
const OWN_FOLDER: &str = "TorBoard";

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Note {
    /// Empty for the usual folder.
    folder: Option<PathBuf>,
    /// An old copy to delete once the app runs from the new one.
    old: Option<PathBuf>,
    /// The owner just changed the folder and waits for the app to come back.
    changed: bool,
}

/// A folder the owner could use.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Choice {
    /// What the owner picked. Empty for the usual folder.
    pub picked: Option<PathBuf>,
    /// The folder itself, or one inside it if it holds other things.
    pub folder: PathBuf,
    /// It already holds TorBoard's data.
    pub filled: bool,
    /// The service that seems to copy this folder to the internet.
    pub synced: Option<&'static str>,
}

/// Where the data is.
#[derive(Debug, Clone)]
pub struct Place {
    pub folder: PathBuf,
    /// The usual folder, with the note in it. `None` when something outside the
    /// app named the folder, so the app cannot change it.
    usual: Option<PathBuf>,
    /// The first start in this folder.
    pub changed: bool,
}

fn filled(folder: &Path) -> bool {
    let communities = || fs::read_dir(folder.join("communities")).is_ok_and(|mut all| all.next().is_some());
    ["app.json", "account.key"].iter().any(|name| folder.join(name).exists()) || communities()
}

/// Goes by the names these services give their folders. A Mac can also copy
/// Desktop and Documents to iCloud without any sign of it in the name.
fn synced(folder: &Path) -> Option<&'static str> {
    let names: Vec<_> = folder
        .components()
        .filter_map(|part| match part {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let any = |test: &dyn Fn(&str) -> bool| names.iter().any(|name| test(name));
    if any(&|n| n.starts_with("onedrive")) {
        Some("OneDrive")
    } else if any(&|n| n.starts_with("dropbox")) {
        Some("Dropbox")
    } else if any(&|n| n.starts_with("google drive") || n.starts_with("googledrive") || n == "my drive") {
        Some("Google Drive")
    } else if any(&|n| n.starts_with("icloud") || n == "mobile documents") {
        Some("iCloud")
    } else if any(&|n| n == "cloudstorage") {
        Some("an online storage service")
    } else if cfg!(target_os = "macos") && names.len() > 2 && ["desktop", "documents"].contains(&names[2].as_str()) {
        Some("iCloud, if it is on for this folder")
    } else {
        None
    }
}

impl Place {
    /// A folder that the app cannot change.
    pub fn fixed(folder: PathBuf) -> Self {
        Self { folder, usual: None, changed: false }
    }

    /// Reads the note, if there is one.
    pub fn find(usual: PathBuf) -> Result<Self> {
        let note = Note::read(&usual)?;
        let folder = note.folder.unwrap_or_else(|| usual.clone());
        Ok(Self { folder, usual: Some(usual), changed: note.changed })
    }

    pub fn can_change(&self) -> bool {
        self.usual.is_some()
    }

    pub fn is_usual(&self) -> bool {
        self.usual.as_ref().is_none_or(|usual| *usual == self.folder)
    }

    /// Whether a chosen folder can be used now. It may be gone with the drive it
    /// is on, and starting there anyway would look as if everything was lost.
    /// This can take as long as the owner needs to answer the system's question
    /// whether TorBoard may use the folder.
    pub fn check(&self) -> Result<()> {
        if self.is_usual() {
            return Ok(());
        }
        let folder = self.folder.display();
        let Err(error) = File::open(self.folder.join(MARK)) else { return Ok(()) };
        match error.kind() {
            ErrorKind::NotFound => bail!(
                "Your data is in {folder}, and that folder is not there now. If it is on another drive, connect the \
                 drive and open TorBoard again."
            ),
            ErrorKind::PermissionDenied if cfg!(target_os = "macos") => bail!(
                "Your data is in {folder}, and your Mac does not let TorBoard use that folder. Allow it in System \
                 Settings, under Privacy & Security, Files & Folders. Then open TorBoard again."
            ),
            ErrorKind::PermissionDenied => bail!("Your data is in {folder}, and TorBoard may not open that folder."),
            _ => Err(error).with_context(|| format!("Cannot use {folder}")),
        }
    }

    /// What picking this folder would mean, or the usual one if none is given.
    pub fn consider(&self, picked: Option<&Path>) -> Result<Choice> {
        let usual = self.usual.as_ref().context("The folder was set outside TorBoard.")?;
        let Some(picked) = picked.filter(|picked| tidy(picked).ok() != tidy(usual).ok()) else {
            ensure!(!self.is_usual(), "TorBoard already keeps its data there.");
            return Ok(Choice { picked: None, folder: usual.clone(), filled: filled(usual), synced: None });
        };
        ensure!(picked.is_dir(), "{} is not a folder.", picked.display());
        let picked = tidy(picked)?;
        let empty = fs::read_dir(&picked).context("TorBoard cannot open that folder.")?.next().is_none();
        let folder = if empty || filled(&picked) { picked.clone() } else { picked.join(OWN_FOLDER) };
        if folder.exists() && !filled(&folder) {
            let empty = fs::read_dir(&folder)?.next().is_none();
            ensure!(empty, "{} already holds something else. Choose another folder.", folder.display());
        }
        let here = tidy(&self.folder).unwrap_or_else(|_| self.folder.clone());
        ensure!(folder != here, "TorBoard already keeps its data there.");
        ensure!(
            !folder.starts_with(&here) && !here.starts_with(&folder),
            "That is inside TorBoard's current folder, or around it. Choose another one."
        );
        Ok(Choice { picked: Some(picked), filled: filled(&folder), synced: synced(&folder), folder })
    }

    /// Copies everything to a new folder and compares it. Nothing changes for
    /// the app yet. After a failure, nothing is left behind.
    pub fn copy(&self, to: &Path) -> Result<()> {
        // Before anything that a failure would delete again.
        ensure!(!filled(to), "{} already holds data.", to.display());
        let made = !to.exists();
        fs::create_dir_all(to).with_context(|| format!("TorBoard cannot write in {}", to.display()))?;
        let result = self.copy_all(to);
        if result.is_err() {
            clear(to);
            if made {
                _ = fs::remove_dir(to);
            }
        }
        result.context("Nothing was moved")
    }

    fn copy_all(&self, to: &Path) -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // Not every kind of drive knows permissions.
            _ = fs::set_permissions(to, fs::Permissions::from_mode(0o700));
        }
        self.mark(to)?;
        for name in OURS {
            copy(&self.folder.join(name), &to.join(name))?;
        }
        Ok(())
    }

    /// Copies the small files again, which may have changed since, and makes
    /// the new folder the one to use from the next start. Only after `copy`.
    pub fn switch(&self, to: &Path) -> Result<()> {
        let mut small = OURS.iter().filter(|name| name.ends_with(".json"));
        let result = small
            .try_for_each(|name| copy(&self.folder.join(name), &to.join(name)))
            .and_then(|()| self.point(to, Some(self.folder.clone())));
        if result.is_err() {
            // Or this copy would look like data to use, the next time.
            clear(to);
        }
        result
    }

    /// Uses a folder as it is, with the data in it or with none yet. What is in
    /// the current one stays there.
    pub fn adopt(&self, to: &Path) -> Result<()> {
        fs::create_dir_all(to)
            .map_err(anyhow::Error::from)
            .and_then(|()| self.mark(to))
            .with_context(|| format!("TorBoard cannot write in {}", to.display()))?;
        self.point(to, None)
    }

    fn mark(&self, folder: &Path) -> Result<()> {
        if self.usual.as_deref() != Some(folder) {
            fs::write(folder.join(MARK), ABOUT)?;
        }
        Ok(())
    }

    fn point(&self, to: &Path, old: Option<PathBuf>) -> Result<()> {
        let usual = self.usual.as_ref().context("The folder was set outside TorBoard.")?;
        let folder = (usual != to).then(|| to.to_owned());
        Note { folder, old, changed: true }.write(usual)
    }

    /// Deletes the old copy, now that the app runs from the new one.
    pub fn clear_old(&self) -> Result<()> {
        let Some(usual) = self.usual.as_ref().filter(|_| self.changed) else { return Ok(()) };
        let old = Note::read(usual)?.old;
        if let Some(old) = old
            && tidy(&old).is_ok_and(|old| tidy(&self.folder).is_ok_and(|here| here != old))
        {
            clear(&old);
            if old != *usual {
                // Only when nothing else is in it.
                _ = fs::remove_dir(&old);
            }
        }
        let folder = (!self.is_usual()).then(|| self.folder.clone());
        Note { folder, old: None, changed: false }.write(usual)
    }
}

impl Note {
    const FILE: &str = "place.json";

    fn read(usual: &Path) -> Result<Self> {
        match fs::read(usual.join(Self::FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).context("place.json is damaged"),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error).context("cannot read place.json"),
        }
    }

    fn write(&self, usual: &Path) -> Result<()> {
        let (path, new) = (usual.join(Self::FILE), usual.join("place.json.new"));
        fs::create_dir_all(usual)?;
        fs::write(&new, serde_json::to_vec_pretty(self)?)?;
        File::open(&new)?.sync_all().ok();
        Ok(fs::rename(&new, &path)?)
    }
}

/// The same folder always gets the same path. Windows' own form of it, with
/// `\\?\` in front, is one that people and other programs do not expect.
fn tidy(path: &Path) -> Result<PathBuf> {
    let full = fs::canonicalize(path).with_context(|| format!("cannot open {}", path.display()))?;
    let text = full.to_string_lossy();
    Ok(match text.strip_prefix(r"\\?\") {
        Some(rest) if cfg!(windows) => match rest.strip_prefix(r"UNC\") {
            Some(share) => PathBuf::from(format!(r"\\{share}")),
            None => PathBuf::from(rest),
        },
        _ => full,
    })
}

/// Deletes TorBoard's own files and nothing else.
fn clear(folder: &Path) {
    for name in OURS.iter().chain(&[MARK, "app.lock", "downloads"]) {
        let path = folder.join(name);
        let result = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        if let Err(error) = result
            && error.kind() != ErrorKind::NotFound
        {
            tracing::warn!(%error, path = %path.display(), "could not delete an old copy");
        }
    }
}

fn copy(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        fs::create_dir_all(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            copy(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if from.exists() {
        let failed = || format!("cannot copy {} to {}", from.display(), to.display());
        fs::copy(from, to).map_err(|error| match error.kind() {
            ErrorKind::StorageFull => anyhow::anyhow!("There is not enough room for it there."),
            _ => anyhow::Error::from(error).context(failed()),
        })?;
        // Needs write access on Windows.
        File::options().append(true).open(to).and_then(|file| file.sync_all()).with_context(failed)?;
        ensure!(same(from, to).with_context(failed)?, "{} did not arrive whole.", to.display());
    }
    Ok(())
}

fn same(one: &Path, other: &Path) -> std::io::Result<bool> {
    if fs::metadata(one)?.len() != fs::metadata(other)?.len() {
        return Ok(false);
    }
    let (mut one, mut other) = (BufReader::new(File::open(one)?), BufReader::new(File::open(other)?));
    let (mut a, mut b) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    loop {
        let read = one.read(&mut a)?;
        if read == 0 {
            return Ok(true);
        }
        other.read_exact(&mut b[..read])?;
        if a[..read] != b[..read] {
            return Ok(false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn some_data(folder: &Path) {
        fs::create_dir_all(folder.join("communities/one/segments")).unwrap();
        fs::write(folder.join("app.json"), "{}").unwrap();
        fs::write(folder.join("communities/one/segments/a.jsonl"), "a post\n".repeat(20_000)).unwrap();
        fs::write(folder.join("browser file"), "not ours").unwrap();
    }

    #[test]
    fn data_moves_and_the_old_copy_goes_after_the_next_start() {
        let all = tempfile::tempdir().unwrap();
        let (usual, drive) = (all.path().join("usual"), all.path().join("drive"));
        some_data(&usual);
        fs::create_dir(&drive).unwrap();
        fs::write(drive.join("holiday.jpg"), "x").unwrap();

        let place = Place::find(usual.clone()).unwrap();
        let choice = place.consider(Some(&drive)).unwrap();
        assert_eq!(choice.folder, tidy(&drive).unwrap().join("TorBoard"), "beside what is there");
        assert!(!choice.filled);
        place.copy(&choice.folder).unwrap();
        assert_eq!(Place::find(usual.clone()).unwrap().folder, usual, "not before the switch");
        fs::write(usual.join("app.json"), "{\"nickname\":\"new\"}").unwrap();
        place.switch(&choice.folder).unwrap();
        assert!(usual.join("app.json").exists());

        let place = Place::find(usual.clone()).unwrap();
        assert_eq!(place.folder, choice.folder);
        place.check().unwrap();
        place.clear_old().unwrap();
        assert!(!usual.join("app.json").exists() && !usual.join("communities").exists());
        assert!(usual.join("browser file").exists());
        assert_eq!(fs::read_to_string(place.folder.join("app.json")).unwrap(), "{\"nickname\":\"new\"}");
        let moved = fs::read(place.folder.join("communities/one/segments/a.jsonl")).unwrap();
        assert_eq!(moved.len(), 7 * 20_000);

        // And back.
        assert!(!Place::find(usual.clone()).unwrap().changed);
        let choice = place.consider(Some(&usual)).unwrap();
        assert_eq!(choice, place.consider(None).unwrap());
        assert_eq!(choice.folder, usual);
        place.copy(&usual).unwrap();
        place.switch(&usual).unwrap();
        let place = Place::find(usual.clone()).unwrap();
        assert!(place.is_usual() && usual.join("app.json").exists());
        place.clear_old().unwrap();
        assert!(usual.join("app.json").exists() && usual.join("browser file").exists());
        assert!(!drive.join("TorBoard").exists());
        assert!(drive.join("holiday.jpg").exists());
    }

    #[test]
    fn a_missing_drive_is_noticed() {
        let all = tempfile::tempdir().unwrap();
        let (usual, drive) = (all.path().join("usual"), all.path().join("drive"));
        some_data(&usual);
        fs::create_dir(&drive).unwrap();
        let place = Place::find(usual.clone()).unwrap();
        place.check().unwrap();
        place.copy(&drive).unwrap();
        place.switch(&drive).unwrap();
        fs::rename(&drive, all.path().join("away")).unwrap();
        assert!(Place::find(usual.clone()).unwrap().check().is_err());
        fs::create_dir(&drive).unwrap();
        let place = Place::find(usual.clone()).unwrap();
        assert!(place.check().is_err(), "an empty folder in its place is not enough");

        // Found again under another name.
        let choice = place.consider(Some(&all.path().join("away"))).unwrap();
        assert!(choice.filled);
        place.adopt(&choice.folder).unwrap();
        Place::find(usual).unwrap().check().unwrap();
    }

    #[test]
    fn a_failed_copy_leaves_nothing_behind() {
        let all = tempfile::tempdir().unwrap();
        let (usual, there) = (all.path().join("usual"), all.path().join("there"));
        some_data(&usual);
        let place = Place::find(usual.clone()).unwrap();
        fs::create_dir(&there).unwrap();
        // Something in the way, where a file has to go.
        fs::create_dir(there.join("app.json.new")).unwrap();
        fs::create_dir_all(there.join("following.json/x")).unwrap();
        fs::write(usual.join("following.json"), "{}").unwrap();
        assert!(place.copy(&there).is_err());
        assert!(!there.join("app.json").exists() && !there.join("communities").exists());
        assert_eq!(Place::find(usual.clone()).unwrap().folder, usual);
        assert!(usual.join("app.json").exists());

        // What was there before stays.
        some_data(&all.path().join("other"));
        assert!(place.copy(&all.path().join("other")).is_err());
        assert!(all.path().join("other/communities").exists());
    }

    #[test]
    fn bad_places_are_refused_and_synced_ones_named() {
        let all = tempfile::tempdir().unwrap();
        let usual = all.path().join("usual");
        some_data(&usual);
        let place = Place::find(usual.clone()).unwrap();
        assert!(place.consider(None).is_err() && place.consider(Some(&usual)).is_err());
        assert!(place.consider(Some(&usual.join("communities"))).is_err());
        assert!(!Place::fixed(usual).can_change());
        for (path, service) in [
            ("/home/kim/Dropbox/TorBoard", Some("Dropbox")),
            ("/Users/kim/Library/Mobile Documents/com~apple~CloudDocs", Some("iCloud")),
            ("/Users/kim/Library/CloudStorage/GoogleDrive-kim/My Drive", Some("Google Drive")),
            ("/c/Users/kim/OneDrive - Work/Forum", Some("OneDrive")),
            ("/media/kim/backup", None),
        ] {
            assert_eq!(synced(Path::new(path)), service, "{path}");
        }
    }
}
