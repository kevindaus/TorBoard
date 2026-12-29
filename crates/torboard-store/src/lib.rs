//! Files on disk. Everything shared is plain text that opens in any editor:
//!
//! ```text
//! account.key                      secret, never shared
//! communities/<community id>/
//!   genesis.json
//!   recent.jsonl                   records not yet in a segment
//!   segments/<from>_<to>_<hash>.jsonl
//!   manifests/<publisher>.json
//!   settings.json                  this person's blocks, follows and lists
//!   arrivals.jsonl                 when each record arrived here
//!   seen.json                      days online, and when accounts were first seen
//! ```
//!
//! Several programs can use one folder at a time. Each takes the community's
//! lock around a read or a change.

use serde::{Serialize, de::DeserializeOwned};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use torboard_core::{AccountId, RecordId};

#[derive(Debug, Clone)]
pub struct Home(PathBuf);

impl Home {
    pub fn open(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        fs::create_dir_all(path.join("communities"))?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Reads a 32-byte secret stored as hex, such as `account.key`.
    pub fn secret(&self, name: &str) -> io::Result<Option<[u8; 32]>> {
        let Some(text) = read_optional(&self.0.join(name))? else { return Ok(None) };
        text.trim().parse::<RecordId>().map(|id| Some(id.0)).map_err(io::Error::other)
    }

    /// Never replaces an existing secret.
    pub fn save_secret(&self, name: &str, secret: &[u8; 32]) -> io::Result<()> {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(self.0.join(name))?;
        writeln!(file, "{}", RecordId(*secret))?;
        file.sync_all()
    }

    pub fn communities(&self) -> io::Result<Vec<RecordId>> {
        let mut ids = Vec::new();
        for entry in fs::read_dir(self.0.join("communities"))? {
            let entry = entry?;
            if let Some(id) = entry.file_name().to_str().and_then(|name| name.parse().ok())
                && entry.path().join("genesis.json").exists()
            {
                ids.push(id);
            }
        }
        ids.sort();
        Ok(ids)
    }

    pub fn folder(&self, community: &RecordId) -> Folder {
        Folder(self.0.join("communities").join(community.to_string()))
    }
}

/// One community's folder.
#[derive(Debug, Clone)]
pub struct Folder(PathBuf);

/// Held while a program reads or changes a folder.
pub struct Lock(#[allow(dead_code)] File);

impl Folder {
    pub fn create(&self, genesis: &str) -> io::Result<()> {
        fs::create_dir_all(self.0.join("segments"))?;
        fs::create_dir_all(self.0.join("manifests"))?;
        if !self.0.join("genesis.json").exists() {
            self.replace("arrivals.jsonl", b"")?;
            self.replace("genesis.json", format!("{genesis}\n").as_bytes())?;
        }
        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn lock(&self) -> io::Result<Lock> {
        let file = OpenOptions::new().create(true).truncate(false).write(true).open(self.0.join(".lock"))?;
        file.lock()?;
        Ok(Lock(file))
    }

    pub fn genesis(&self) -> io::Result<String> {
        Ok(fs::read_to_string(self.0.join("genesis.json"))?.trim_end().to_owned())
    }

    /// Whole lines of a file from byte `from`, and where they end. A line cut
    /// short by a crash is left out.
    pub fn read_lines(&self, name: &str, from: u64) -> io::Result<(Vec<String>, u64)> {
        let mut file = match File::open(self.0.join(name)) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Vec::new(), 0)),
            file => file?,
        };
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let whole = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |at| at + 1);
        let lines = String::from_utf8_lossy(&bytes[..whole]).lines().map(str::to_owned).collect();
        Ok((lines, from + whole as u64))
    }

    /// Bytes on disk, history files included.
    pub fn size(&self) -> u64 {
        let files = [self.0.clone(), self.0.join("segments")].into_iter().filter_map(|d| fs::read_dir(d).ok());
        let sizes = files.flatten().filter_map(|entry| entry.ok()?.metadata().ok());
        sizes.filter(|m| m.is_file()).map(|m| m.len()).sum()
    }

    pub fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }

    pub fn len_of(&self, name: &str) -> u64 {
        fs::metadata(self.0.join(name)).map_or(0, |m| m.len())
    }

    /// Adds lines at byte `at`, which must be the end of the last whole line.
    /// Anything after it is the remains of a crash and is overwritten.
    pub fn append(&self, name: &str, at: u64, lines: &[&str]) -> io::Result<u64> {
        let path = self.0.join(name);
        let mut file = OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
        file.set_len(at)?;
        file.seek(SeekFrom::Start(at))?;
        let mut text = lines.join("\n");
        text.push('\n');
        file.write_all(text.as_bytes())?;
        file.sync_data()?;
        Ok(at + text.len() as u64)
    }

    /// File names of segments, oldest first.
    pub fn segments(&self) -> io::Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in fs::read_dir(self.0.join("segments"))? {
            let name = entry?.file_name();
            if let Some(name) = name.to_str().filter(|n| n.ends_with(".jsonl")) {
                names.push(name.to_owned());
            }
        }
        names.sort();
        Ok(names)
    }

    pub fn segment_path(&self, name: &str) -> PathBuf {
        self.0.join("segments").join(name)
    }

    pub fn manifests(&self) -> io::Result<Vec<String>> {
        let mut lines = Vec::new();
        for entry in fs::read_dir(self.0.join("manifests"))? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "json") {
                lines.push(fs::read_to_string(path)?.trim_end().to_owned());
            }
        }
        Ok(lines)
    }

    pub fn save_manifest(&self, publisher: &AccountId, line: &str) -> io::Result<()> {
        self.replace(&format!("manifests/{publisher}.json"), format!("{line}\n").as_bytes())
    }

    pub fn load<T: DeserializeOwned + Default>(&self, name: &str) -> io::Result<T> {
        match read_optional(&self.0.join(name))? {
            Some(text) => Ok(serde_json::from_str(&text)?),
            None => Ok(T::default()),
        }
    }

    pub fn save<T: Serialize>(&self, name: &str, value: &T) -> io::Result<()> {
        self.replace(name, &serde_json::to_vec_pretty(value)?)
    }

    /// Writes a temporary file and renames it, so a crash leaves either the old
    /// or the new contents.
    pub fn replace(&self, name: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.0.join(name);
        let temporary = path.with_extension("tmp");
        let mut file = File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(temporary, path)
    }
}

fn read_optional(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_cut_short_by_a_crash_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let folder = Home::open(dir.path()).unwrap().folder(&RecordId([1; 32]));
        folder.create("{}").unwrap();
        let end = folder.append("recent.jsonl", 0, &["one", "two"]).unwrap();
        let path = folder.path().join("recent.jsonl");
        fs::write(&path, format!("{}thr", fs::read_to_string(&path).unwrap())).unwrap();

        let (lines, at) = folder.read_lines("recent.jsonl", 0).unwrap();
        assert_eq!((lines, at), (vec!["one".to_owned(), "two".to_owned()], end));
        folder.append("recent.jsonl", at, &["four"]).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\nfour\n");
    }

    #[test]
    fn a_secret_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::open(dir.path()).unwrap();
        assert_eq!(home.secret("account.key").unwrap(), None);
        home.save_secret("account.key", &[7; 32]).unwrap();
        assert!(home.save_secret("account.key", &[8; 32]).is_err());
        assert_eq!(home.secret("account.key").unwrap(), Some([7; 32]));
    }
}
