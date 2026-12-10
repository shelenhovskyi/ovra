//! Quiet daily copies of Ovra's database (idea 9): one at start and then
//! at most once a day while no agent works, through the [`Backups`]
//! service. Settings > About says when the last was made (`info.backups`)
//! and opens the folder (`info.show_backups`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::Core;
use crate::path::RelPath;
use crate::protocol::info::{BackupState, InfoEvent, InfoRequest, InfoResponse};
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::Backups;

/// A copy is due this long after the last.
const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// The folder under the data directory the copies go to.
pub(crate) const FOLDER: &str = "backups";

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

pub(crate) fn handle(core: &Core, request: InfoRequest) -> Result<Response, ProtocolError> {
    match request {
        InfoRequest::Get | InfoRequest::Backups => {}
        InfoRequest::ShowBackups => {
            let Some(data) = core.data_dir().filter(|_| core.backups().service.is_some()) else {
                return Err(ProtocolError::new(
                    ErrorCode::Unavailable,
                    "this Ovra makes no backups",
                ));
            };
            let folder = RelPath::parse(FOLDER)
                .map_err(|_| ProtocolError::new(ErrorCode::Internal, "bad backups folder"))?;
            core.opener().reveal(data, &folder)?;
        }
        InfoRequest::Export { .. }
        | InfoRequest::ShowExports
        | InfoRequest::ReceiveImport { .. }
        | InfoRequest::Import { .. } => {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "export and import come next",
            ));
        }
    }
    Ok(Response::Info(InfoResponse::Backups(state(core))))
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
