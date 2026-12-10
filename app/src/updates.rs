//! Ovra's own updates (ADR 0043, `docs/specs/updates.md`): the core's
//! [`Updates`] through `tauri-plugin-updater`, used from Rust only (the
//! window has no updater permission). Only a build the release job made
//! has one: it names its channel (`OVRA_RELEASE_CHANNEL`) and the key its
//! updates must be signed with (`app/updater.pub`).

use std::sync::{Arc, Mutex, PoisonError};

use ovra_core::protocol::update::{Release, UpdateChannel};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{BoxFuture, Result, Updates};
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Wry};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The public half of the owner's minisign key; empty until the owner
/// makes one.
const PUBKEY: &str = include_str!("../updater.pub");
/// Each channel's feed, `<FEEDS>/<channel>.json`: assets of the fixed
/// release `channels`, which only the release job writes.
const FEEDS: &str = "https://github.com/shelenhovskyi/ovra/releases/download/channels";

/// The channel this build was released on; `None` in a build from source,
/// or without a key.
fn released_on() -> Option<UpdateChannel> {
    if PUBKEY.trim().is_empty() {
        return None;
    }
    match option_env!("OVRA_RELEASE_CHANNEL")? {
        "stable" => Some(UpdateChannel::Stable),
        "beta" => Some(UpdateChannel::Beta),
        _ => None,
    }
}

/// The updater plugin, in a release build only.
pub(crate) fn plugin() -> Option<TauriPlugin<Wry, tauri_plugin_updater::Config>> {
    released_on()?;
    Some(
        tauri_plugin_updater::Builder::new()
            .pubkey(PUBKEY.trim())
            .build(),
    )
}

/// The core's [`Updates`], in a release build only.
pub(crate) fn service(app: &AppHandle) -> Option<Arc<dyn Updates>> {
    let built = released_on()?;
    Some(Arc::new(AppUpdates {
        app: app.clone(),
        built,
        ready: Mutex::new(None),
    }))
}

struct AppUpdates {
    app: AppHandle,
    built: UpdateChannel,
    /// The last build downloaded and verified, waiting for the press.
    ready: Mutex<Option<(Update, Vec<u8>)>>,
}

impl std::fmt::Debug for AppUpdates {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppUpdates")
            .field("built", &self.built)
            .finish_non_exhaustive()
    }
}

impl AppUpdates {
    async fn fetch_on(&self, channel: UpdateChannel) -> Result<Option<Release>> {
        let feed = format!("{FEEDS}/{}.json", channel.as_str());
        let url = tauri::Url::parse(&feed).map_err(|e| failed(e.to_string()))?;
        let app = self.app.clone();
        let updater = self
            .app
            .updater_builder()
            // The Windows installer quits Ovra without `RunEvent::Exit`.
            .on_before_exit(move || crate::before_exit(&app))
            .endpoints(vec![url])
            .and_then(tauri_plugin_updater::UpdaterBuilder::build)
            .map_err(said)?;
        // Only a newer version, whose signature names that version
        // (`requireSignedVersion` in tauri.conf.json).
        let Some(update) = updater.check().await.map_err(said)? else {
            return Ok(None);
        };
        let release = Release {
            version: update.version.clone(),
            notes: update.body.clone().unwrap_or_default(),
        };
        let have = self
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
            .is_some_and(|(ready, _)| ready.version == update.version);
        if !have {
            // `download` checks the signature before it returns the bytes.
            let bytes = update.download(|_, _| {}, || {}).await.map_err(said)?;
            *self.ready.lock().unwrap_or_else(PoisonError::into_inner) = Some((update, bytes));
        }
        Ok(Some(release))
    }
}

impl Updates for AppUpdates {
    fn built_channel(&self) -> UpdateChannel {
        self.built
    }

    fn fetch(&self, channel: UpdateChannel) -> BoxFuture<'_, Result<Option<Release>>> {
        Box::pin(self.fetch_on(channel))
    }

    fn install_and_restart(&self) -> Result<()> {
        let Some((update, bytes)) = self
            .ready
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        else {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "no update is ready",
            ));
        };
        // Verifies the bytes again, then replaces the app (Windows: starts
        // the installer, which quits Ovra).
        update.install(&bytes).map_err(said)?;
        self.app.request_restart();
        Ok(())
    }
}

fn said(e: tauri_plugin_updater::Error) -> ProtocolError {
    match e {
        tauri_plugin_updater::Error::Reqwest(_) | tauri_plugin_updater::Error::Network(_) => {
            failed("Could not reach github.com".to_owned())
        }
        other => failed(other.to_string()),
    }
}

fn failed(why: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, why)
}
