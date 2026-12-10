//! Live review diffs: while a worker runs, a watch on its worktree turns
//! file changes into `review.changed` for the worker's latest item, so the
//! inbox shows its diff as it grows, not only when a turn ends.

use std::time::Duration;

use tokio::sync::broadcast;

use super::{overlap, review};
use crate::Core;
use crate::protocol::Event;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::fs::FsEvent;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::ReviewEvent;
use crate::services::EventSink;

/// Each watch is a full one (tree walk, OS watches per folder, `git status`),
/// so a worker on a large repository uses watches the main checkout may
/// then lack; a worker's own watch limit is not reported to anyone.
///
/// At most one `review.changed` per worker this often: each one makes the
/// inbox list and diff again, while an agent may write many times a second.
const EVERY: Duration = Duration::from_secs(1);

/// The id the file service knows a worker's watch by. Its events go only to
/// this module, never to clients.
fn id(session: &SessionId) -> ProjectId {
    ProjectId(format!("worktree:{}", session.0))
}

/// Starts watching `session`'s worktree, if it is a running worker with
/// one and not yet watched. Without a file watcher or a runtime nothing is
/// watched, and the diff refreshes at turn ends as before.
pub(super) fn start(core: &Core, session: &SessionId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(entry) = review::of_session(core, session) else {
        return;
    };
    if entry.mode != SessionMode::Isolated {
        return;
    }
    let state = core.orchestration_state();
    if !state.lock().watches.insert(session.clone()) {
        return;
    }
    // Checked after taking the place, so an end that comes in between
    // finds it and lets go.
    let ended = core
        .sessions()
        .find(session, |s| s.status().is_ended())
        .unwrap_or(true);
    if ended {
        state.lock().watches.remove(session);
        return;
    }
    let (tx, rx) = broadcast::channel(16);
    let looks = state.looks();
    looks.watching(entry.workspace.dir.clone(), id(session), tx.subscribe());
    let watched = core
        .fs_service()
        .watch(id(session), entry.workspace.dir, EventSink::new(tx));
    if watched.is_err() {
        looks.unwatched(&id(session));
        state.lock().watches.remove(session);
        return;
    }
    // The worker ended while the watch was set up: `stop` found nothing
    // to unwatch yet, so let go here.
    if !state.lock().watches.contains(session) {
        core.fs_service().unwatch(&id(session));
        looks.unwatched(&id(session));
        return;
    }
    runtime.spawn(forward(core.downgrade(), session.clone(), rx));
}

/// Stops watching `session`'s worktree; it ended.
pub(super) fn stop(core: &Core, session: &SessionId) {
    let state = core.orchestration_state();
    if state.lock().watches.remove(session) {
        core.fs_service().unwatch(&id(session));
        state.looks().unwatched(&id(session));
    }
}

/// Emits `review.changed` for changes in the worktree, at most once per
/// [`EVERY`], until the watch ends or the core goes.
async fn forward(
    core: crate::core::WeakCore,
    session: SessionId,
    mut rx: broadcast::Receiver<Event>,
) {
    let mut due = false;
    loop {
        if !due {
            match rx.recv().await {
                Ok(event) if changes(&event) => {}
                Ok(_) => continue,
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => return,
            }
        }
        let Some(core) = core.upgrade() else {
            return;
        };
        // Its files moved on: not spinning (`agents::stuck`).
        crate::agents::stuck::files_changed(&core, &session);
        if let Some(entry) = review::of_session(&core, &session) {
            core.emit(ReviewEvent::Changed {
                project: entry.project,
                id: entry.id,
            });
        }
        overlap::check(&core, &session).await;
        drop(core);
        tokio::time::sleep(EVERY).await;
        due = false;
        loop {
            match rx.try_recv() {
                Ok(event) => due |= changes(&event),
                Err(broadcast::error::TryRecvError::Lagged(_)) => due = true,
                Err(broadcast::error::TryRecvError::Empty) => break,
                // The worker ended; its turn end refreshes the item.
                Err(broadcast::error::TryRecvError::Closed) => return,
            }
        }
    }
}

/// Whether `event` may change what the worker's diff shows.
fn changes(event: &Event) -> bool {
    matches!(
        event,
        Event::Fs(FsEvent::Changed { .. } | FsEvent::GitChanged { .. })
    )
}
