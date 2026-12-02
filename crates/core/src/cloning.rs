//! `projects.clone`: a repository copied into a new folder by the forge in
//! the background, then added as a project the person does not trust yet.
//! The core hands out ids and keeps a cancel flag for each running clone.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::Core;
use crate::protocol::projects::{CloneId, ProjectsEvent};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::CloneCancel;

/// The longest address a clone accepts, in bytes.
const MAX_URL: usize = 2048;

#[derive(Debug, Default)]
pub(crate) struct Clones {
    last: AtomicU64,
    /// Cancel flags of the clones that run.
    running: Mutex<BTreeMap<CloneId, CloneCancel>>,
}

impl Clones {
    fn running(&self) -> std::sync::MutexGuard<'_, BTreeMap<CloneId, CloneCancel>> {
        self.running
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Starts cloning `url` into `parent`/`name`; `name` is already checked.
pub(crate) fn start(
    core: &Core,
    url: String,
    parent: PathBuf,
    name: String,
) -> Result<CloneId, ProtocolError> {
    if !parent.is_absolute() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the folder for a new project must be an absolute path",
        ));
    }
    let url = url.trim().to_owned();
    if url.is_empty() || url.len() > MAX_URL {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "Paste the repository's address, such as https://github.com/owner/repo.",
        ));
    }
    let clones = core.clones();
    let id = CloneId(clones.last.fetch_add(1, Ordering::Relaxed) + 1);
    let cancel = CloneCancel::default();
    clones.running().insert(id, cancel.clone());
    let core = core.clone();
    let dest = parent.join(name);
    tokio::spawn(async move {
        let forge = core.forge();
        let cloned = forge
            .clone_repo(id, url, dest.clone(), core.sink(), cancel.clone())
            .await;
        core.clones().running().remove(&id);
        // A cancel that came after git finished is too late: the clone stays.
        let done = match cloned {
            Err(_) if cancel.is_cancelled() => ProjectsEvent::CloneDone {
                id,
                project: None,
                error: None,
                cancelled: true,
            },
            Ok(()) => match core.add_cloned(&dest) {
                Ok(project) => ProjectsEvent::CloneDone {
                    id,
                    project: Some(project),
                    error: None,
                    cancelled: false,
                },
                Err(error) => failed(id, error),
            },
            Err(error) => failed(id, error),
        };
        core.sink().emit(done);
    });
    Ok(id)
}

fn failed(id: CloneId, error: ProtocolError) -> ProjectsEvent {
    ProjectsEvent::CloneDone {
        id,
        project: None,
        error: Some(error),
        cancelled: false,
    }
}

/// Stops the clone `id` if it still runs.
pub(crate) fn cancel(core: &Core, id: CloneId) {
    if let Some(flag) = core.clones().running().remove(&id) {
        flag.cancel();
    }
}

#[cfg(test)]
mod tests;
