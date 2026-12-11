//! A part's work that is already in the project closes by itself
//! (2026-12-11): when the lead, the person or another part copied every
//! change of an open part's copy into the project's folder, nothing is
//! left to decide, so Ovra closes the item as kept instead of leaving a
//! Review card for the person. Nothing is copied: each file already holds
//! the part's version (`copies::in_project`). Only a merge policy inside
//! the task: no access is given and nothing new lands.

use super::{copies, review};
use crate::Core;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::review::ReviewState;

/// Looks, in the background, whether the work of any part of the task
/// `session` leads or works in is already in the project, and closes it.
pub(super) fn consider(core: &Core, session: &SessionId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (core, session) = (core.clone(), session.clone());
    runtime.spawn(async move { close(&core, &session).await });
}

/// [`consider`], awaited.
pub(super) async fn close(core: &Core, session: &SessionId) {
    let task = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| t.has_session(session))
        .cloned();
    let Some(task) = task else {
        return;
    };
    let Ok(root) = core.root(&task.project) else {
        return;
    };
    for worker in &task.workers {
        if review::busy(core, &worker.session) {
            continue;
        }
        let Some(entry) = review::of_session(core, &worker.session).filter(|e| {
            e.project == task.project
                && e.mode == SessionMode::Isolated
                && e.state == ReviewState::Open
                // Only work its part handed over: one still going on may
                // match the project only so far.
                && e.requested
                // Never past the person's own hand: an Undo of this very
                // close, a comment, a discarded hunk.
                && !e.manual
        }) else {
            continue;
        };
        let Some((_, copy)) = copies::in_project_at(core, &root, worker).await else {
            continue;
        };
        // What the copy alone does not show stays the person's, as for
        // Ovra's and the lead's own keep: changed git hooks or config
        // (unless the part acted as the person, `as_the_person`) and
        // files Ovra never copies.
        let Ok(item) = review::item(core, &entry).await else {
            continue;
        };
        let git = !item.git_changes.is_empty() || item.git_unchecked;
        if (git && !review::as_the_person(core, &entry)) || item.files.iter().any(|f| f.blocked) {
            continue;
        }
        // The fingerprint of the very look compared: Keep refuses if the
        // copy changed since, so nothing unseen lands.
        let Ok((_, fingerprint, _)) = review::listed(core, &entry, Some(&copy)).await else {
            continue;
        };
        // Every file already as the part wrote it: Keep copies nothing and
        // only records the decision, which Undo takes back.
        let choice = review::Keep {
            commit: None,
            fingerprint,
            include_protected: true,
            auto: false,
            words: Some(review::IN_PROJECT.to_owned()),
        };
        if let Err(e) = review::keep(core, &entry.id, choice).await {
            tracing::debug!(review = %entry.id.0, "work already in the project not closed: {e}");
        }
    }
}

/// Whether the work of `entry`'s part is still all in its project: read
/// again under the Keep's claim on the project's folder, as the look in
/// [`close`] came before it and the folder may have changed since.
pub(super) async fn still(core: &Core, entry: &review::Entry) -> bool {
    let worker = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .flat_map(|t| &t.workers)
        .find(|w| w.session == entry.session)
        .cloned();
    let (Some(worker), Ok(root)) = (worker, core.root(&entry.project)) else {
        return false;
    };
    copies::in_project_at(core, &root, &worker).await.is_some()
}
