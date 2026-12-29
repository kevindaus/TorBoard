//! Updates from the project's GitHub releases. Whoever can sign one decides
//! what runs on everyone's computer, so the key never goes to GitHub.
//! See "Releases" in the README.

use crate::engine::{Engine, Problem};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use serde::Serialize;
use std::{ops::Range, sync::Arc, time::Duration};
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// Public keys, one per line: the usual one and a spare. An update needs a
/// signature from either.
const KEYS: &str = include_str!("../update-keys.txt");
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

#[derive(Serialize)]
pub struct Updates {
    version: &'static str,
    /// Whether this copy knows a key to check updates with.
    possible: bool,
    /// Whether to look for updates without being asked.
    automatic: bool,
    /// Asking GitHub would show it the usual address.
    vpn_only: bool,
}

#[derive(Serialize)]
pub struct Release {
    version: String,
    notes: String,
}

fn keys() -> Vec<&'static str> {
    KEYS.lines().map(str::trim).filter(|key| !key.is_empty()).collect()
}

/// Both a key and a signature name the key pair they belong to, in the same
/// place on their second line. This only selects a key. It proves nothing.
fn key_pair(text: &str) -> Option<Vec<u8>> {
    const ID: Range<usize> = 2..10;
    let text = String::from_utf8(BASE64_STANDARD.decode(text.trim()).ok()?).ok()?;
    let line = BASE64_STANDARD.decode(text.lines().nth(1)?.trim()).ok()?;
    Some(line.get(ID)?.to_vec())
}

fn key_for<'a>(signature: &str, keys: &[&'a str]) -> Result<&'a str> {
    let signer = key_pair(signature).context("The update's signature is damaged.")?;
    keys.iter()
        .find(|key| key_pair(key).as_ref() == Some(&signer))
        .copied()
        .context("The update is not signed with TorBoard's key, so it was not installed.")
}

async fn ask(app: &AppHandle, key: &str) -> Result<Option<Update>> {
    // The download itself may take longer.
    let updater = app.updater_builder().pubkey(key).build()?;
    match tokio::time::timeout(ANSWER_WITHIN, updater.check()).await {
        // Also when nothing has been released yet.
        Ok(Err(Error::ReleaseNotFound)) => Ok(None),
        Ok(found) => found.context("Could not ask GitHub for updates"),
        Err(_) => bail!("GitHub did not answer."),
    }
}

async fn find(app: &AppHandle, engine: &Engine) -> Result<Option<Update>> {
    engine.may_ask_github()?;
    let keys = keys();
    let first = keys.first().context("This copy of TorBoard can't update itself.")?;
    let Some(update) = ask(app, first).await? else { return Ok(None) };
    let key = key_for(&update.signature, &keys)?;
    if key == *first { Ok(Some(update)) } else { ask(app, key).await }
}

#[tauri::command]
pub async fn updates(engine: State<'_, Arc<Engine>>) -> Result<Updates, ()> {
    Ok(Updates {
        version: env!("CARGO_PKG_VERSION"),
        possible: !keys().is_empty(),
        automatic: engine.looks_for_updates(),
        vpn_only: engine.ways().only.is_some(),
    })
}

#[tauri::command]
pub async fn look_for_updates_automatically(engine: State<'_, Arc<Engine>>, on: bool) -> Result<(), Problem> {
    Ok(engine.look_for_updates(on)?)
}

#[tauri::command]
pub async fn look_for_update(
    app: AppHandle,
    engine: State<'_, Arc<Engine>>,
    asked: bool,
) -> Result<Option<Release>, Problem> {
    if !asked && (keys().is_empty() || !engine.looks_for_updates() || engine.may_ask_github().is_err()) {
        return Ok(None);
    }
    let found = find(&app, &engine).await?;
    Ok(found.map(|u| Release { version: u.version, notes: u.body.unwrap_or_default() }))
}

/// Downloads the update, checks its signature, installs it and restarts.
#[tauri::command]
pub async fn install_update(app: AppHandle, engine: State<'_, Arc<Engine>>, version: String) -> Result<(), Problem> {
    install(&app, &engine, &version).await?;
    // On Windows the installer does this.
    app.restart();
}

async fn install(app: &AppHandle, engine: &Engine, version: &str) -> Result<()> {
    engine.ready_to_restart()?;
    let update = find(app, engine).await?.context("There is no newer version.")?;
    ensure!(update.version == version, "Version {} came out meanwhile. Look again to see it.", update.version);
    let file = tokio::select! {
        file = update.download(|_, _| {}, || {}) => file.context("The update was not installed")?,
        () = engine.must_not_ask_github() => bail!("Stopped, because TorBoard now connects only through your VPN."),
    };
    engine.ready_to_restart()?;
    tracing::info!("installing version {version}");
    update.install(file).context("The update could not be installed")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made for these tests with `tauri signer generate` and `tauri signer sign`.
    const USUAL: &str = include_str!("../tests/usual.pub");
    const SPARE: &str = include_str!("../tests/spare.pub");
    const BY_SPARE: &str = include_str!("../tests/by-spare.sig");

    #[test]
    fn an_update_may_be_signed_with_the_spare_key() {
        assert_eq!(key_for(BY_SPARE, &[USUAL, SPARE]).unwrap(), SPARE);
        assert!(key_for(BY_SPARE, &[USUAL]).is_err());
        assert!(key_for("nonsense", &[USUAL, SPARE]).is_err());
    }

    #[test]
    fn the_keys_in_this_app_can_be_read() {
        for key in keys() {
            assert!(key_pair(key).is_some(), "{key}");
        }
    }
}
