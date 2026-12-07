//! A session on Fable whose plan runs no Fable (some plans give it only
//! with usage credits): Ovra moves it to Opus, tries the turn again at once
//! and starts the project's later Ultra work on Opus until Ovra starts
//! again (`docs/specs/coordinator-setup.md` §4).

use crate::orchestration::Written;
use crate::protocol::agents::{AgentKind, AgentModel, MessageFrom};
use crate::protocol::levels::{Level, LevelBy, LevelPick};

use super::{AgentHost, level_of};

/// What the agent reads as its turn goes again.
pub(crate) const NOTE: &str = "Ovra: Fable is not available on this plan, so you now run on \
                               Opus. Go on with the task from where it stopped.";

/// Why the session runs on Opus, as its level says.
pub(crate) const WHY: &str = "Fable is not available on this plan.";

/// Words of an error that say the plan or account runs no Fable.
const REFUSED: [&str; 8] = [
    "requires usage credits",
    "not available",
    "isn't available",
    "not have access",
    "no access",
    "not allowed",
    "invalid model",
    "not found",
];

/// Whether an error says the plan runs no Fable.
pub(crate) fn refused(error: &str) -> bool {
    let error = error.to_lowercase();
    error.contains("fable") && REFUSED.iter().any(|w| error.contains(w))
}

impl AgentHost {
    /// The turn failed because the plan runs no Fable: a Claude session on
    /// Fable goes on on Opus, at the same effort and context.
    pub(super) fn off_fable(&self) {
        let set = self.sessions.find(&self.session, |s| {
            let info = s.info();
            if info.agent != AgentKind::Claude || info.model != Some(AgentModel::Fable) {
                return None;
            }
            let level = Level {
                model: Some(AgentModel::Opus),
                ..level_of(&info)
            };
            let pick = LevelPick {
                by: LevelBy::Cap,
                why: Some(WHY.to_owned()),
            };
            let told = s.set_level(level, Some(pick));
            let note = vec![(NOTE.to_owned(), MessageFrom::Ovra)];
            let kept = s.keep(note, Vec::new(), Written::now(false), true).is_ok();
            Some((told, level, s.process(), kept))
        });
        let Ok(Some((told, level, process, kept))) = set else {
            return;
        };
        if let Some(core) = self.sessions.core() {
            crate::orchestration::fable_refused(&core);
        }
        if let Some(told) = told {
            self.sink.emit(told);
        }
        if let Some(process) = process {
            let _ = process.set_level(level);
        }
        if kept {
            // Sent once the failed turn ends; at once if it already has.
            self.send_queued();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::refused;

    #[test]
    fn only_a_fable_refusal_counts() {
        assert!(refused(
            "Fable 5 requires usage credits. Turn them on in Settings."
        ));
        assert!(refused("API Error: 404 model: claude-fable-5-2 not found"));
        assert!(refused("Fable isn't available on your plan"));
        assert!(!refused("API Error: 529 Overloaded"));
        assert!(!refused("Opus requires usage credits."));
        assert!(!refused("Fable is thinking"));
    }
}
