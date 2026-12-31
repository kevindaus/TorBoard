//! Updates from the project's GitHub releases, or from members who have them.
//! Whoever can sign one decides what runs on everyone's computer, so the key
//! never goes to GitHub.
//! See "Releases" in the README.

use crate::engine::{Engine, Problem};
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine as _, prelude::BASE64_STANDARD};
use semver::Version;
use serde::Serialize;
use std::{ops::Range, sync::Arc, time::Duration};
use tauri::{AppHandle, State};
use tauri_plugin_updater::{Error, Update, Updater, UpdaterExt};
use torboard_engine::release::{Package, Release, Signed};

/// Public keys, one per line: the usual one and a spare. An update needs a
/// signature from either.
const KEYS: &str = include_str!("../update-keys.txt");
const NO_KEYS: &str = "This copy of TorBoard can't update itself.";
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
pub struct Offer {
    version: String,
    notes: String,
}

pub fn keys() -> Vec<String> {
    KEYS.lines().map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned).collect()
}

/// The version of this copy.
pub fn version() -> Version {
    env!("CARGO_PKG_VERSION").parse().expect("a version")
}

/// Both a key and a signature name the key pair they belong to, in the same
/// place on their second line. This only selects a key. It proves nothing.
fn key_pair(text: &str) -> Option<Vec<u8>> {
    const ID: Range<usize> = 2..10;
    let text = String::from_utf8(BASE64_STANDARD.decode(text.trim()).ok()?).ok()?;
    let line = BASE64_STANDARD.decode(text.lines().nth(1)?.trim()).ok()?;
    Some(line.get(ID)?.to_vec())
}

fn key_for<'a>(signature: &str, keys: &'a [String]) -> Result<&'a str> {
    let signer = key_pair(signature).context("The update's signature is damaged.")?;
    keys.iter()
        .find(|key| key_pair(key).as_ref() == Some(&signer))
        .map(String::as_str)
        .context("The update is not signed with TorBoard's key, so it was not installed.")
}

/// Asks GitHub for a newer version and keeps what the project's key signed.
async fn ask_github(app: &AppHandle, engine: &Engine) -> Result<()> {
    engine.may_ask_github()?;
    let updater = updater(app, keys().first().context(NO_KEYS)?)?;
    let update = match tokio::time::timeout(ANSWER_WITHIN, updater.check()).await {
        // Also when nothing has been released yet.
        Ok(Ok(None) | Err(Error::ReleaseNotFound)) => return Ok(()),
        Ok(Ok(Some(update))) => update,
        Ok(Err(error)) => return Err(error).context("Could not ask GitHub for updates"),
        Err(_) => bail!("GitHub did not answer."),
    };
    let signed: Signed = update
        .raw_json
        .get("signed")
        .and_then(|signed| serde_json::from_value(signed.clone()).ok())
        .context("The new version on GitHub is not signed, so it was ignored.")?;
    engine.shelf()?.offer(signed).context("The new version on GitHub was ignored")?;
    Ok(())
}

/// Asks GitHub, unless it would see an address it should not, and members.
async fn find(app: &AppHandle, engine: &Engine) -> Result<Option<Arc<Release>>> {
    ensure!(!keys().is_empty(), NO_KEYS);
    let ask_members = async {
        match engine.member() {
            Ok(member) => member.ask_for_release(usize::MAX).await,
            // A newer version may be what gets it going again.
            Err(_) => Vec::new(),
        }
    };
    let (github, members) = tokio::join!(ask_github(app, engine), ask_members);
    let found = engine.update();
    if found.is_none() && members.is_empty() {
        github.context("No connected member could tell, and neither could GitHub")?;
    }
    Ok(found)
}

fn updater(app: &AppHandle, key: &str) -> Result<Updater> {
    // The download itself may take longer.
    Ok(app.updater_builder().pubkey(key).build()?)
}

/// What the updater needs to install a release on this system.
fn prepare(app: &AppHandle, release: &Release) -> Result<Update> {
    let keys = keys();
    let restore = |key: &str| -> Result<Update> {
        let text = serde_json::from_str(&release.signed.text)?;
        let update = updater(app, key)?.restore_update(text).context("There is no installer for this computer")?;
        update.context("There is no newer version.")
    };
    let update = restore(keys.first().context(NO_KEYS)?)?;
    restore(key_for(&update.signature, &keys)?)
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
) -> Result<Option<Offer>, Problem> {
    if !asked && (keys().is_empty() || !engine.looks_for_updates()) {
        return Ok(None);
    }
    let found = find(&app, &engine).await?;
    Ok(found.map(|r| Offer { version: r.version.to_string(), notes: r.notes.clone() }))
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
    let release = engine.update().context("There is no newer version.")?;
    ensure!(
        release.version.to_string() == version,
        "Version {} came out meanwhile. Look again to see it.",
        release.version
    );
    let update = prepare(app, &release)?;
    let same = |(_, package): &(&String, &Package)| package.signature == update.signature;
    let (platform, _) = release.packages.iter().find(same).context("There is no installer for this computer.")?;
    let file = download(engine, &release, platform, &update).await?;
    // Checked once more, and passed on after the restart.
    let shelf = engine.shelf()?.clone();
    if let Err(error) = tokio::task::block_in_place(|| shelf.keep(&release, platform, &file)) {
        tracing::warn!(%error, "could not keep the installer for others");
    }
    engine.ready_to_restart()?;
    tracing::info!("installing version {version}");
    update.install(file).context("The update could not be installed")
}

/// Gets the installer from this computer, from GitHub or from other members.
async fn download(engine: &Engine, release: &Release, platform: &str, update: &Update) -> Result<Vec<u8>> {
    if let Some(file) = engine.shelf()?.stored(release, platform) {
        return Ok(file);
    }
    let from_github = async {
        engine.may_ask_github()?;
        tokio::select! {
            file = update.download(|_, _| {}, || {}) => Ok(file?),
            () = engine.must_not_ask_github() => bail!("TorBoard now connects only through your VPN."),
        }
    };
    match from_github.await {
        Ok(file) => return Ok(file),
        Err(error) => tracing::info!(%error, "not from GitHub, so asking other members for the installer"),
    }
    engine.member()?.fetch_installer(release, platform).await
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
        let both = [USUAL, SPARE].map(str::to_owned);
        assert_eq!(key_for(BY_SPARE, &both).unwrap(), SPARE);
        assert!(key_for(BY_SPARE, &both[..1]).is_err());
        assert!(key_for("nonsense", &both).is_err());
    }

    #[test]
    fn the_keys_in_this_app_can_be_read() {
        for key in keys() {
            assert!(key_pair(&key).is_some(), "{key}");
        }
    }
}
