//! A Keep whose push could not reach the remote (`docs/specs/pr-first.md`,
//! "Offline"): kept with the task and tried again by itself after 1, 4 and
//! 15 minutes, then each time the project's reviews are read (the project
//! opens, also after a restart, which keeps the waits but not their
//! timers), at most once a minute. Each item of the task waits on its own;
//! nothing is lost: an item stays open until its work is on the pull
//! request.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::time::Instant;

use serde::{Deserialize, Serialize};

use super::super::review::{self, Landed};
use super::with;
use crate::Core;
use crate::protocol::ErrorCode;
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::ReviewId;

/// When it is tried again by itself, after each failure in turn.
const AFTER: [Duration; 3] = [
    Duration::from_secs(60),
    Duration::from_secs(4 * 60),
    Duration::from_secs(15 * 60),
];

/// The least time between two tries when the project opens.
const AT_MOST_EVERY: Duration = Duration::from_secs(60);

/// What the task's board says while a push waits.
const WAITS: &str = "Waiting for the network to push.";

/// A Keep that waits for the network.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(in super::super) struct Waiting {
    item: ReviewId,
    keep: Landed,
    /// Tries that failed for the network so far.
    tries: u8,
    /// Which wait this is, so an older timer does not try a newer one.
    #[serde(skip)]
    generation: u64,
    /// A try is on its way: a timer, or one going out now, until it ends.
    #[serde(skip)]
    due: bool,
    #[serde(skip)]
    tried: Option<Instant>,
}

/// Equal when what is kept on disk is: a try or a timer alone does not
/// make the state worth saving again.
impl PartialEq for Waiting {
    fn eq(&self, other: &Self) -> bool {
        self.item == other.item && self.keep == other.keep && self.tries == other.tries
    }
}

impl Eq for Waiting {}

/// Generations are numbered within one run: a wait read back after a
/// restart has none (0) until [`resume`] gives it one.
static GENERATIONS: AtomicU64 = AtomicU64::new(1);

fn next_generation() -> u64 {
    GENERATIONS.fetch_add(1, Ordering::Relaxed)
}

/// Item `item`'s Keep `keep` could not reach the remote: it waits with
/// task `task` and is tried again by itself.
pub(in super::super) fn wait(core: &Core, task: &TaskId, item: &ReviewId, keep: Landed) {
    let generation = next_generation();
    let started = with(core, task, |l| {
        let first = l.offline.is_empty();
        let tries = l
            .offline
            .iter()
            .find(|w| &w.item == item)
            .map_or(0, |w| w.tries);
        let delay = AFTER.get(usize::from(tries)).copied();
        l.offline.retain(|w| &w.item != item);
        l.offline.push(Waiting {
            item: item.clone(),
            keep,
            tries: tries.saturating_add(1),
            generation,
            due: delay.is_some(),
            tried: Some(Instant::now()),
        });
        (first, delay)
    });
    let Some((first, delay)) = started else {
        return;
    };
    if first {
        super::super::board::record(core, task, WAITS.to_owned());
    }
    if let Some(delay) = delay {
        let (core, task, item) = (core.downgrade(), task.clone(), item.clone());
        tokio::spawn(async move {
            tokio::time::sleep(delay).await;
            if let Some(core) = core.upgrade() {
                again(&core, &task, &item, generation).await;
            }
        });
    }
}

/// Item `item`'s work reached the pull request, or it was decided another
/// way: nothing of it waits.
pub(in super::super) fn done(core: &Core, task: &TaskId, item: &ReviewId) {
    with(core, task, |l| l.offline.retain(|w| &w.item != item));
}

/// The project opened: each of its waiting pushes with no try on its way
/// is tried once more, unless it was tried less than [`AT_MOST_EVERY`] ago.
/// Each try gets a new generation, so two waits read back after a restart
/// (both without one) are never taken for each other.
pub(in super::super) fn resume(core: &Core, project: &ProjectId) {
    let tasks: Vec<TaskId> = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .filter(|t| &t.project == project)
        .map(|t| t.id.clone())
        .collect();
    for task in tasks {
        let due: Vec<(ReviewId, u64)> = with(core, &task, |l| {
            l.offline
                .iter_mut()
                .filter(|w| !w.due && !w.tried.is_some_and(|t| t.elapsed() < AT_MOST_EVERY))
                .map(|w| {
                    w.due = true;
                    w.generation = next_generation();
                    (w.item.clone(), w.generation)
                })
                .collect()
        })
        .unwrap_or_default();
        for (item, generation) in due {
            let (core, task) = (core.clone(), task.clone());
            tokio::spawn(async move { again(&core, &task, &item, generation).await });
        }
    }
}

/// Tries item `item`'s wait `generation` of task `task` again, as the same Keep; a
/// failure for the network waits once more ([`wait`]), any other ends the
/// wait and says why, unless the wait ended or was renewed meanwhile (the
/// person's own Keep landed it, or failed again for the network).
async fn again(core: &Core, task: &TaskId, item: &ReviewId, generation: u64) {
    let waiting = with(core, task, |l| {
        let w = current(l, item, generation)?;
        w.due = true;
        w.tried = Some(Instant::now());
        Some(w.clone())
    })
    .flatten();
    let Some(waiting) = waiting else {
        return;
    };
    let kept = review::keep(core, &waiting.item, waiting.keep.again()).await;
    // Still this wait: nothing else ended or renewed it while it went.
    let still = with(core, task, |l| {
        current(l, item, generation)
            .map(|w| w.due = false)
            .is_some()
    })
    .unwrap_or(false);
    match kept {
        // Kept by another way meanwhile too: nothing waits.
        Ok(_) => done(core, task, &waiting.item),
        Err(e) if e.code == ErrorCode::Offline => {}
        Err(e) if still => {
            done(core, task, &waiting.item);
            let said = format!("The kept work was not pushed: {}", e.message);
            super::super::board::record(core, task, said);
        }
        Err(_) => {}
    }
}

/// Item `item`'s wait in landing `l`, while it is still wait `generation`.
fn current<'l>(
    l: &'l mut super::Landing,
    item: &ReviewId,
    generation: u64,
) -> Option<&'l mut Waiting> {
    l.offline
        .iter_mut()
        .find(|w| &w.item == item && w.generation == generation)
}
