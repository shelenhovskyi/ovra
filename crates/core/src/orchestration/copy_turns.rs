//! Going back to an earlier turn in a task's own copy
//! (`docs/specs/rewind.md`): one agent in its copy, which nobody else
//! writes, so the copy goes back whole to how it was before that turn.
//! Turn 1 starts from the item's base; later turns from the snapshot
//! [`super::step`] takes as they start. Kept with the live review item, so
//! a turn before a Keep or a take is never gone back to.

use serde::{Deserialize, Serialize};

use super::review::{self, Entry, live};
use super::{Result, not_found};
use crate::Core;
use crate::path::RelPath;
use crate::protected;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::{ErrorCode, ProtocolError};

/// The most turns kept per item.
const MAX: usize = 100;

/// A copy's turns to go back to, and the last go-back's undo.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct Turns {
    /// `(turn, snapshot as it started)`, oldest first, from turn 2.
    list: Vec<(u32, String)>,
    /// The copy just before the last go-back, until the next turn starts.
    undo: Option<String>,
    /// Turn 1 cannot be gone back to: the item followed a decision, or
    /// older turns were let go.
    #[serde(default)]
    no_base: bool,
}

impl Turns {
    /// An item opened after the person decided on the one before.
    pub(super) fn after_decision() -> Self {
        Self {
            no_base: true,
            ..Self::default()
        }
    }

    /// Turn `turn` started from `snapshot`: what a go-back left to undo ends.
    pub(super) fn started(&mut self, turn: u32, snapshot: String) {
        self.undo = None;
        self.list.retain(|(t, _)| *t < turn);
        self.list.push((turn, snapshot));
        if self.list.len() > MAX {
            self.list.remove(0);
            self.no_base = true;
        }
    }

    /// The snapshots git must keep.
    pub(super) fn snapshots(&self) -> impl Iterator<Item = String> + '_ {
        self.list
            .iter()
            .map(|(_, s)| s.clone())
            .chain(self.undo.clone())
    }
}

/// The live item of `session`'s own copy, if it has one and no take.
fn item(core: &Core, session: &SessionId) -> Option<Entry> {
    let state = core.orchestration_state();
    let state = state.lock();
    state
        .reviews
        .iter()
        .find(|r| &r.session == session && r.mode == SessionMode::Isolated && live(r.state))
        .filter(|r| !r.has_take())
        .cloned()
}

/// The turns of `session` whose copy can be set back to before them:
/// none without a live item.
pub(crate) fn turns(core: &Core, session: &SessionId) -> Vec<u32> {
    let Some(entry) = item(core, session) else {
        return Vec::new();
    };
    // Turn 1 starts from the base.
    (!entry.turns.no_base)
        .then_some(1)
        .into_iter()
        .chain(entry.turns.list.iter().map(|(t, _)| *t))
        .collect()
}

/// Sets `session`'s copy back to before `turn`. Answers the files set back.
pub(crate) async fn go_back(core: &Core, session: &SessionId, turn: u32) -> Result<Vec<String>> {
    let entry = item(core, session).ok_or_else(|| not_found("a copy to go back in"))?;
    let before = match turn {
        1 if !entry.turns.no_base => Some(entry.workspace.base.clone()),
        _ => entry
            .turns
            .list
            .iter()
            .find(|(t, _)| *t == turn)
            .map(|(_, s)| s.clone()),
    };
    let before = before.ok_or_else(|| not_found(format!("a snapshot before turn {turn}")))?;
    let dir = entry.workspace.dir.clone();
    let worktrees = core.worktrees();
    let now = worktrees.snapshot(dir.clone()).await?;
    let paths = put(core, &entry, &now, &before).await?;
    review::update(core, &entry.id, |e| e.turns.undo = Some(now))?;
    Ok(paths)
}

/// Puts back what the last go-back set back. Answers the files put back.
pub(crate) async fn undo(core: &Core, session: &SessionId) -> Result<Vec<String>> {
    let entry = item(core, session).ok_or_else(|| not_found("a copy to go back in"))?;
    let from =
        entry.turns.undo.clone().ok_or_else(|| {
            ProtocolError::new(ErrorCode::Conflict, "there is no go-back to undo")
        })?;
    let now = core.worktrees().look(entry.workspace.dir.clone()).await?;
    let paths = put(core, &entry, &now, &from).await?;
    review::update(core, &entry.id, |e| e.turns.undo = None)?;
    Ok(paths)
}

/// Puts the files of the copy that differ between `now` and `from` back
/// as `from` has them; protected files' placeholders stay.
async fn put(core: &Core, entry: &Entry, now: &str, from: &str) -> Result<Vec<String>> {
    let dir = entry.workspace.dir.clone();
    let worktrees = core.worktrees();
    let deltas = worktrees
        .diff(dir.clone(), from.to_owned(), now.to_owned())
        .await?;
    let mut names: Vec<String> = deltas
        .iter()
        .filter(|d| !protected::is_placeholder(d))
        .flat_map(|d| std::iter::once(d.path.clone()).chain(d.from.clone()))
        .collect();
    names.sort();
    names.dedup();
    let paths = names
        .iter()
        .map(|p| RelPath::parse(p))
        .collect::<Result<Vec<_>>>()?;
    if !paths.is_empty() {
        worktrees.restore(dir, from.to_owned(), paths).await?;
    }
    Ok(names)
}
