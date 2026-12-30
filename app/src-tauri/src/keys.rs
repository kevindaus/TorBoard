//! Where the 12 words that make up an account are kept on this computer.

use anyhow::{Context, Result};
use std::{fs, io::Write, path::Path};
use torboard_core::AccountId;

/// A place for secrets. The app uses the operating system's; tests use another.
pub trait Store: Send + Sync {
    fn save(&self, account: &AccountId, words: &str) -> Result<()>;
    fn load(&self, account: &AccountId) -> Result<String>;
}

/// Keychain on macOS, Credential Manager on Windows, and Secret Service (GNOME
/// Keyring, KWallet) on Linux.
pub struct System;

impl System {
    fn entry(account: &AccountId) -> Result<keyring::Entry> {
        Ok(keyring::Entry::new("TorBoard", &account.to_string())?)
    }
}

impl Store for System {
    fn save(&self, account: &AccountId, words: &str) -> Result<()> {
        Ok(Self::entry(account)?.set_password(words)?)
    }

    fn load(&self, account: &AccountId) -> Result<String> {
        Ok(Self::entry(account)?.get_password()?)
    }
}

const FILE: &str = "account.words";

/// For computers without a password store. Never replaces an existing file.
pub fn save_file(folder: &Path, words: &str) -> Result<()> {
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(folder.join(FILE)).with_context(|| format!("cannot write {FILE}"))?;
    writeln!(file, "{words}")?;
    Ok(file.sync_all()?)
}

pub fn load_file(folder: &Path) -> Result<String> {
    let words = fs::read_to_string(folder.join(FILE)).with_context(|| format!("cannot read {FILE}"))?;
    Ok(words.trim().to_owned())
}
