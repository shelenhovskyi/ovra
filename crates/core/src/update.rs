//! Ovra updating itself (`update.*`, `docs/specs/updates.md`, ADR 0043):
//! a minute after start and then every six hours the core asks the
//! [`Updates`] service for a newer build on the person's channel; a found
//! build waits, downloaded and verified, until the person presses Restart
//! to update. The phone never reaches this domain (`companion.rs`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::Core;
use crate::core::WeakCore;
use crate::protocol::update::{
    Release, UpdateChannel, UpdateEvent, UpdateRequest, UpdateResponse, UpdateState,
};
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::Updates;

/// The first look, after start's own work settled.
const FIRST: Duration = Duration::from_secs(60);
/// Between looks.
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// The person's channel, when it differs from the build's.
const CHANNEL_FILE: &str = "update-channel";
/// The build Restart to update installed, kept for What's new.
const NEW_FILE: &str = "whats-new.json";

#[derive(Debug)]
pub(crate) struct State {
    service: Option<Arc<dyn Updates>>,
    dir: Option<PathBuf>,
    now: Mutex<UpdateState>,
    /// One look at a time.
    looking: AtomicBool,
    /// One install at a time.
    installing: AtomicBool,
    /// The clock runs once per core.
    started: AtomicBool,
}

impl State {
    pub(crate) fn new(service: Option<Arc<dyn Updates>>, dir: Option<PathBuf>) -> Self {
        let mut now = UpdateState {
            available: service.is_some(),
            version: env!("CARGO_PKG_VERSION").to_owned(),
            ..UpdateState::default()
        };
        if let Some(service) = &service {
            now.channel = read_channel(dir.as_ref()).unwrap_or_else(|| service.built_channel());
            now.whats_new = read_new(dir.as_ref(), &now.version);
        }
        Self {
            service,
            dir,
            now: Mutex::new(now),
            looking: AtomicBool::new(false),
            installing: AtomicBool::new(false),
            started: AtomicBool::new(false),
        }
    }

    fn get(&self) -> UpdateState {
        self.now
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn file(&self, name: &str) -> Option<PathBuf> {
        self.dir.as_ref().map(|dir| dir.join(name))
    }
}

pub(crate) async fn handle(core: &Core, request: UpdateRequest) -> Result<Response, ProtocolError> {
    let state = core.updates();
    match request {
        UpdateRequest::Get => {}
        UpdateRequest::Check => {
            service(core)?;
            look(core).await;
        }
        UpdateRequest::SetChannel { channel } => {
            let service = service(core)?;
            if let Some(file) = state.file(CHANNEL_FILE) {
                // The build's own channel needs no file.
                let _ = if channel == service.built_channel() {
                    std::fs::remove_file(file).or(Ok(()))
                } else {
                    std::fs::write(file, channel.as_str())
                };
            }
            change(core, |now| {
                // A build found on the other channel is not this channel's.
                if now.channel != channel {
                    now.ready = None;
                }
                now.channel = channel;
            });
            look(core).await;
        }
        UpdateRequest::Restart => {
            service(core)?;
            if state.get().ready.is_none() {
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "no update is ready",
                ));
            }
            // Agents never stop for an update: it waits until nothing runs.
            if core.quit_warning().is_some() {
                change(core, |now| now.waiting = true);
            } else {
                restart(core).await;
            }
        }
        UpdateRequest::Seen => {
            if let Some(file) = state.file(NEW_FILE) {
                let _ = std::fs::remove_file(file);
            }
            change(core, |now| now.whats_new = None);
        }
    }
    Ok(Response::Update(UpdateResponse::State(state.get())))
}

/// Installs the ready build and starts Ovra again; on failure says why.
async fn restart(core: &Core) {
    let state = core.updates();
    let (Some(service), Some(ready)) = (state.service.clone(), state.get().ready) else {
        return;
    };
    if state.installing.swap(true, Ordering::AcqRel) {
        return;
    }
    let _clear = Clear(&state.installing);
    if let Some(file) = state.file(NEW_FILE)
        && let Ok(json) = serde_json::to_vec(&ready)
    {
        let _ = std::fs::write(file, json);
    }
    let failed = match tokio::task::spawn_blocking(move || service.install_and_restart()).await {
        Ok(result) => result.err().map(|e| e.message),
        Err(e) => Some(e.to_string()),
    };
    if let Some(why) = failed {
        if let Some(file) = state.file(NEW_FILE) {
            let _ = std::fs::remove_file(file);
        }
        // The service let go of the build: the next look fetches it again.
        change(core, |now| {
            now.waiting = false;
            now.ready = None;
            now.problem = Some(why);
        });
    }
}

/// After sessions changed: a Restart to update that waited for the agents
/// goes ahead once nothing runs.
pub(crate) fn sessions_changed(core: &Core) {
    if !core.updates().get().waiting || core.quit_warning().is_some() {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let core = core.clone();
    runtime.spawn(async move {
        // Once: a second change while this runs finds `waiting` cleared.
        let first = {
            let mut now = core
                .updates()
                .now
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            std::mem::replace(&mut now.waiting, false)
        };
        if first {
            restart(&core).await;
        }
    });
}

impl Core {
    /// Starts looking for updates a minute from now and every six hours
    /// after; nothing in a build without [`Updates`]. Called by the app
    /// once it is up, never by `Core::build` (tests drive looks directly).
    pub fn look_for_updates(&self) {
        let state = self.updates();
        if state.service.is_none() || state.started.swap(true, Ordering::Relaxed) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        runtime.spawn(clock(self.downgrade()));
    }
}

async fn clock(weak: WeakCore) {
    let mut wait = FIRST;
    loop {
        tokio::time::sleep(wait).await;
        wait = EVERY;
        let Some(core) = weak.upgrade() else {
            return;
        };
        look(&core).await;
    }
}

/// Clears a flag when dropped, also when the look's future is dropped.
struct Clear<'a>(&'a AtomicBool);

impl Drop for Clear<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Looks on the person's channel, again if it changed meanwhile; a second
/// ask while one runs answers with the state as it is.
async fn look(core: &Core) {
    let state = core.updates();
    let Some(service) = state.service.clone() else {
        return;
    };
    if state.looking.swap(true, Ordering::AcqRel) {
        return;
    }
    let _clear = Clear(&state.looking);
    loop {
        let channel = state.get().channel;
        change(core, |now| now.busy = true);
        let found = service.fetch(channel).await;
        let mut stale = false;
        change(core, |now| {
            // The channel changed while this look ran: its answer is stale.
            if now.channel != channel {
                stale = true;
                return;
            }
            now.busy = false;
            now.checked_at_ms = Some(crate::agents::now_ms());
            match found {
                Ok(Some(release)) => {
                    now.ready = Some(release);
                    now.problem = None;
                }
                Ok(None) => now.problem = None,
                Err(e) => now.problem = Some(e.message),
            }
        });
        if !stale {
            return;
        }
    }
}

fn change(core: &Core, f: impl FnOnce(&mut UpdateState)) {
    let state = core.updates();
    let after = {
        let mut now = state.now.lock().unwrap_or_else(PoisonError::into_inner);
        let before = now.clone();
        f(&mut now);
        if *now == before {
            return;
        }
        now.clone()
    };
    core.emit(UpdateEvent::Changed(after));
}

fn service(core: &Core) -> Result<Arc<dyn Updates>, ProtocolError> {
    core.updates().service.clone().ok_or_else(|| {
        ProtocolError::new(ErrorCode::Unavailable, "this build does not update itself")
    })
}

fn read_channel(dir: Option<&PathBuf>) -> Option<UpdateChannel> {
    let text = std::fs::read_to_string(dir?.join(CHANNEL_FILE)).ok()?;
    match text.trim() {
        "stable" => Some(UpdateChannel::Stable),
        "beta" => Some(UpdateChannel::Beta),
        _ => None,
    }
}

/// What's new, when the build Restart to update installed is the one
/// running; a file left from an install that did not happen is dropped.
fn read_new(dir: Option<&PathBuf>, version: &str) -> Option<Release> {
    let file = dir?.join(NEW_FILE);
    let bytes = std::fs::read(&file).ok()?;
    match serde_json::from_slice::<Release>(&bytes) {
        Ok(release) if release.version == version => Some(release),
        _ => {
            let _ = std::fs::remove_file(file);
            None
        }
    }
}

#[cfg(test)]
mod tests;
