//! Quiet daily copies of Ovra's database (idea 9): one at start and then
//! at most once a day while no agent works, through the [`Backups`]
//! service. Settings > About says when the last was made (`info.backups`)
//! and opens the folder (`info.show_backups`). Export all and Import
//! (`docs/specs/export-import.md`) go through the same service.

mod merge;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::Core;
use crate::path::RelPath;
use crate::protocol::info::{BackupState, Imported, InfoEvent, InfoRequest, InfoResponse};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::Backups;

/// A copy is due this long after the last.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// The folder under the data directory the copies go to.
pub(crate) const FOLDER: &str = "backups";
/// The folder exports go to (`docs/specs/export-import.md`).
const EXPORTS: &str = "exports";
/// The most base64 `info.receive_import` takes: 45 MiB of file.
const MAX_RECEIVED: usize = 45 * 1024 * 1024 / 3 * 4;

#[derive(Debug, Default)]
pub(crate) struct State {
    service: Option<Arc<dyn Backups>>,
    /// The newest copy's time, once read.
    last: Mutex<Option<Option<u64>>>,
    /// A copy is being made.
    busy: AtomicBool,
}

impl State {
    pub(crate) fn new(service: Option<Arc<dyn Backups>>) -> Self {
        Self {
            service,
            ..Self::default()
        }
    }

    fn last(&self) -> Option<Option<u64>> {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_last(&self, last: Option<u64>) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(last);
    }
}

pub(crate) async fn handle(core: &Core, request: InfoRequest) -> Result<Response, ProtocolError> {
    match request {
        // The crash methods go to `crate::crash`.
        InfoRequest::Get
        | InfoRequest::Backups
        | InfoRequest::Crash
        | InfoRequest::DismissCrash
        | InfoRequest::WindowError { .. } => {}
        InfoRequest::ShowBackups => reveal(core, FOLDER)?,
        InfoRequest::ShowExports => {
            reveal(core, EXPORTS)?;
            return Ok(Response::Ok(OkResponse::Ok));
        }
        InfoRequest::Export { ui } => {
            let service = service(core)?;
            let version = env!("CARGO_PKG_VERSION");
            let name = blocking(move || service.export(&ui, version)).await?;
            return Ok(Response::Info(InfoResponse::Exported { name }));
        }
        InfoRequest::ReceiveImport { data } => {
            use base64::Engine as _;
            if data.len() > MAX_RECEIVED {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "the file is larger than 45 MiB: import it in the desktop app",
                ));
            }
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data)
                .map_err(|_| ProtocolError::new(ErrorCode::BadRequest, "the file is not base64"))?;
            let service = service(core)?;
            let name = blocking(move || service.receive(&bytes)).await?;
            return Ok(Response::Info(InfoResponse::ImportReady { name }));
        }
        InfoRequest::Import { name } => {
            return import(core, name)
                .await
                .map(|done| Response::Info(InfoResponse::Imported(done)));
        }
    }
    Ok(Response::Info(InfoResponse::Backups(state(core))))
}

/// Makes a backup, then merges the export kept as `name`.
async fn import(core: &Core, name: String) -> Result<Imported, ProtocolError> {
    let service = service(core)?;
    let (at, data) = blocking(move || {
        let at = service.back_up()?;
        Ok((at, service.import(&name)?))
    })
    .await?;
    core.backups().set_last(Some(at));
    core.emit(InfoEvent::Backups(state(core)));
    let store = core.project_store();
    for id in &data.added {
        core.first_policy(id)?;
    }
    if let Some(from) = data.agents {
        crate::agents::change_settings(store, |here| {
            merge::agents(here, from, &data.added);
            Ok(())
        })?;
    }
    if let Some(from) = data.groups {
        core.change_groups(|here| {
            merge::groups(here, from, &data.added);
            Ok(())
        })?;
    }
    let added: Vec<_> = data
        .added
        .iter()
        .filter_map(|id| store.get(id).ok())
        .collect();
    if !added.is_empty() {
        core.emit_projects_changed();
    }
    Ok(Imported {
        added,
        missing: data.missing,
        ui: data.ui,
    })
}

fn service(core: &Core) -> Result<Arc<dyn Backups>, ProtocolError> {
    core.backups()
        .service
        .clone()
        .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "this Ovra makes no backups"))
}

/// Runs a [`Backups`] call on a blocking thread.
async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> Result<T, ProtocolError> + Send + 'static,
) -> Result<T, ProtocolError> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?
}

/// Shows `folder` of the data directory in the system file manager.
fn reveal(core: &Core, folder: &str) -> Result<(), ProtocolError> {
    let Some(data) = core.data_dir().filter(|_| core.backups().service.is_some()) else {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this Ovra makes no backups",
        ));
    };
    let folder = RelPath::parse(folder)
        .map_err(|_| ProtocolError::new(ErrorCode::Internal, "bad backups folder"))?;
    core.opener().reveal(data, &folder)
}

fn state(core: &Core) -> BackupState {
    let backups = core.backups();
    BackupState {
        on: backups.service.is_some(),
        last_ms: backups.last().flatten(),
    }
}

/// Makes a copy when none was made in the last day: at start (`idle_only`
/// false) or from the clock while no agent works.
pub(crate) fn tick(core: &Core, now_ms: u64, idle_only: bool) {
    let backups = core.backups();
    let Some(service) = backups.service.clone() else {
        return;
    };
    if idle_only && core.sessions().any_working() {
        return;
    }
    if let Some(Some(last)) = backups.last()
        && now_ms.saturating_sub(last) < DAY_MS
    {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    if backups.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    let core = core.clone();
    runtime.spawn(async move {
        let made = tokio::task::spawn_blocking(move || {
            let last = service.last_backup_ms()?;
            if last.is_some_and(|last| now_ms.saturating_sub(last) < DAY_MS) {
                return Ok((last, false));
            }
            service.back_up().map(|at| (Some(at), true))
        })
        .await;
        let backups = core.backups();
        match made {
            Ok(Ok((last, new))) => {
                backups.set_last(last);
                if new {
                    core.emit(InfoEvent::Backups(state(&core)));
                }
            }
            Ok(Err(e)) => tracing::warn!("backing up the database: {}", e.message),
            Err(e) => tracing::warn!("backing up the database: {e}"),
        }
        backups.busy.store(false, Ordering::SeqCst);
    });
}

#[cfg(test)]
mod tests;
