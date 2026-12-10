//! The last step of a review (`docs/specs/checkpoints.md`, "The last
//! step"): what the session's latest turn changed, for a person who asked
//! for changes and wants to see only the answer. A direct session's turns
//! already have their before snapshots (checkpoints); a worker's latest
//! turn gets one when it starts, if an earlier turn came before it, which
//! its copy can also go back to (`super::copy_turns`).

use std::collections::BTreeMap;

use super::review::{self, Entry, live};
use super::{Result, not_found};
use crate::Core;
use crate::protocol::agents::{SessionId, SessionMode};
use crate::protocol::review::FileChange;
use crate::services::Delta;

/// Turn `turn` (from 1) of `session` started. From the second on, a
/// worker's live items take a snapshot of its worktree, soon: the agent
/// needs a model's answer before its first tool runs.
pub(crate) fn turn_started(core: &Core, session: &SessionId, turn: u32) {
    if turn < 2 {
        return;
    }
    let items: Vec<_> = core
        .orchestration_state()
        .lock()
        .reviews
        .iter()
        .filter(|r| &r.session == session && r.mode == SessionMode::Isolated && live(r.state))
        .map(|r| (r.id.clone(), r.workspace.dir.clone()))
        .collect();
    if items.is_empty() {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let core = core.clone();
    runtime.spawn(async move {
        for (id, dir) in items {
            // Without it, the item shows all its changes only.
            if let Ok(snapshot) = core.worktrees().snapshot(dir).await {
                let _ = review::update(&core, &id, |e| {
                    if live(e.state) {
                        e.turns.started(turn, snapshot.clone());
                        e.step = Some(snapshot);
                    }
                });
            }
        }
    });
}

/// The snapshot the entry's last step compares from, if it has one.
pub(super) async fn base(core: &Core, entry: &Entry) -> Option<String> {
    if !live(entry.state) {
        return None;
    }
    match entry.mode {
        SessionMode::Direct => core.sessions().direct.last_step(&entry.session).await,
        _ => entry.step.clone(),
    }
}

/// [`base`], or `not_found`.
pub(super) async fn required(core: &Core, entry: &Entry) -> Result<String> {
    base(core, entry)
        .await
        .ok_or_else(|| not_found(format!("an earlier step of review {}", entry.id.0)))
}

/// The item's `files` as `deltas` (from the last step's snapshot to now)
/// changed them: only those files, keeping what the item says about each.
pub(super) fn files(files: &[FileChange], deltas: Vec<Delta>) -> Vec<FileChange> {
    let listed: BTreeMap<&str, &FileChange> = files.iter().map(|f| (f.path.as_str(), f)).collect();
    deltas
        .into_iter()
        .filter_map(|d| {
            let file = listed.get(d.path.as_str())?;
            Some(FileChange {
                path: d.path,
                kind: d.kind,
                from: d.from,
                additions: d.additions,
                deletions: d.deletions,
                ..(*file).clone()
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::review::{ChangeKind, ChangedBy};

    fn change(path: &str, kind: ChangeKind, by: ChangedBy) -> FileChange {
        FileChange {
            path: path.into(),
            kind,
            from: None,
            by,
            additions: 5,
            deletions: 0,
            blocked: false,
            protected: path.ends_with(".json"),
        }
    }

    fn delta(path: &str, kind: ChangeKind) -> Delta {
        Delta {
            path: path.into(),
            kind,
            from: None,
            additions: 1,
            deletions: 2,
            version: String::new(),
        }
    }

    #[test]
    fn a_step_keeps_the_items_files_with_the_steps_own_counts() {
        let item = [
            change("a.rs", ChangeKind::Added, ChangedBy::Agent),
            change(".mcp.json", ChangeKind::Modified, ChangedBy::Both),
        ];
        // b.rs changed in the step but is not the item's (the person's own,
        // or set back to how it was): it is left out.
        let step = files(
            &item,
            vec![
                delta("a.rs", ChangeKind::Modified),
                delta(".mcp.json", ChangeKind::Modified),
                delta("b.rs", ChangeKind::Modified),
            ],
        );
        let seen: Vec<_> = step
            .iter()
            .map(|f| {
                (
                    f.path.as_str(),
                    f.kind,
                    f.by,
                    f.protected,
                    f.additions,
                    f.deletions,
                )
            })
            .collect();
        assert_eq!(
            seen,
            [
                ("a.rs", ChangeKind::Modified, ChangedBy::Agent, false, 1, 2),
                (
                    ".mcp.json",
                    ChangeKind::Modified,
                    ChangedBy::Both,
                    true,
                    1,
                    2
                ),
            ]
        );
    }
}
