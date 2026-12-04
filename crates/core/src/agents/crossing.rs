//! The crossing question (`docs/specs/task-boundary.md`, "Crossing the
//! boundary"): when the sandbox kept a contained command out of a folder,
//! Ovra asks the person, on the task's board, to let the task use it. The
//! runtime finds the real folders on the computer; the core holds the line
//! on what may be asked for at all, and asks each folder once.

use super::AgentHost;
use super::grants::{checked, clean};
use crate::protected::COPIES_DIR;
use crate::protocol::agents::BoundaryGrant;

/// The most folders one command asks for.
const PER_COMMAND: usize = 3;
/// The longest path a question shows.
const MAX_PATH: usize = 200;

/// What the agent hears after any such command, whatever was asked: the
/// command's words can name any path, and the answer must not tell the
/// agent what is on the computer.
const NOTE: &str = "The sandbox kept this command out of a path outside this \
task's folder. When the task may be given that folder, Ovra asks the person \
once: do other work meanwhile, and run the command again after an answer that \
starts with \"Applied:\". Do not work around the sandbox.";

impl AgentHost {
    /// What the agent hears after a contained command the sandbox kept out
    /// of a path, with `wanted` the real folders the runtime found (with
    /// `write` when the command wrote there). Each that may be given is
    /// asked of the person once, as the session, so the answer reaches it.
    pub fn after_contained(&self, wanted: Vec<BoundaryGrant>) -> Option<String> {
        let core = self.sessions.core()?;
        if !core.sandbox_contains_commands() {
            return None;
        }
        let Ok(held) = self.sessions.find(&self.session, |s| s.info().grants) else {
            return Some(NOTE.to_owned());
        };
        let Ok(root) = core.root(&self.project) else {
            return Some(NOTE.to_owned());
        };
        for want in wanted.into_iter().take(PER_COMMAND) {
            let plain = want.path.chars().count() <= MAX_PATH
                && !want
                    .path
                    .chars()
                    .any(|c| c.is_control() || crate::untrusted::hides_text(c));
            let Ok(path) = clean(&want.path) else {
                continue;
            };
            // Other tasks' copies are never inside, whatever a grant says.
            if !plain || path.components().any(|c| c.as_os_str() == COPIES_DIR) {
                continue;
            }
            let covering: Vec<_> = held.iter().filter(|g| path.starts_with(&g.path)).collect();
            // Refused under a grant that already writes: the sandbox's own
            // line inside it, which no grant moves.
            if covering.iter().any(|g| g.write) {
                continue;
            }
            // Refused again under a read grant: the command writes.
            let write = want.write || !covering.is_empty();
            if checked(&path, write, core.data_dir(), &root).is_err() {
                continue;
            }
            let grant = BoundaryGrant {
                path: path.display().to_string(),
                write,
            };
            let asked = self
                .sessions
                .find(&self.session, |s| s.session.asked_folders.contains(&grant))
                .unwrap_or(true);
            if asked {
                continue;
            }
            let verb = if write { "change" } else { "read" };
            let reason = format!(
                "A command tried to {verb} {}, outside this task's folder. Let the task {verb} it?",
                grant.path
            );
            let posted = crate::orchestration::ask_for_folder(
                &core,
                (&self.session, &self.project),
                grant.clone(),
                &reason,
            );
            // Kept only once asked, so a refused post is tried again.
            if posted.is_some_and(|r| r.is_ok()) {
                let _ = self
                    .sessions
                    .find(&self.session, |s| s.session.asked_folders.push(grant));
            }
        }
        Some(NOTE.to_owned())
    }
}
