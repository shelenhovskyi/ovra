//! Task names: Claude Code names only the sessions it runs in a terminal,
//! so a task's title starts as the first sentence of its first message
//! (`requests::task_title`). As the first turn starts, Ovra asks the agent once, on its smallest model and without
//! tools, for a name of two to six words. A name the person gave
//! (`agents.rename`) is never replaced, before or after.

use super::requests::title;
use crate::Core;
use crate::protocol::agents::{AgentModel, AgentsEvent, SessionId, TASK_KINDS};
use crate::protocol::levels::Level;

/// What the agent is told; the kinds and the person's request follow it.
const PROMPT: &str = "Name the task that starts with the request below, for a list of tasks: \
two to six words, in the language the request is written in, saying what it is about. \
Keep that very language: a request in Ukrainian gets a Ukrainian name, never a Russian one. \
Reply with the name alone on the first line, without quotes or a full stop. \
On the second line reply with the one word from this list that best says what kind of work it is \
(\"other\" if none fits):";

/// How much of the request goes with it.
const MAX_ASK: usize = 4000;

/// As a turn of `session` starts or ends: names it if it has no name yet.
pub(super) fn name_once(core: &Core, session: &SessionId) {
    let Ok(Some((mut spec, ask))) = core.sessions().find(session, |s| s.wants_name()) else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let cut = ask
        .char_indices()
        .nth(MAX_ASK)
        .map_or(ask.as_str(), |(at, _)| &ask[..at]);
    spec.prompt = format!(
        "{PROMPT} {}\n\n<request>\n{cut}\n</request>",
        TASK_KINDS.join(", ")
    );
    spec.level = Level {
        model: Some(AgentModel::Haiku),
        ..Level::default()
    };
    spec.resume = None;
    // Only the request: no tools, no servers, nothing to write.
    spec.tools = None;
    spec.servers.clear();
    spec.images.clear();
    spec.add_dirs.clear();
    spec.sandbox.work_dir_read_only = true;
    spec.sandbox.write.clear();
    spec.sandbox.more_work_dirs.clear();
    spec.sandbox.forward.clear();
    spec.sandbox.expose.clear();
    let (core, session) = (core.downgrade(), session.clone());
    runtime.spawn(async move {
        let Some(asked) = core.upgrade() else { return };
        let answer = asked.agents_ctx().runtime.ask_once(spec).await;
        drop(asked);
        let answer = match answer {
            Ok(answer) => answer,
            Err(e) => {
                tracing::warn!(session = %session.0, "the agent could not name the task: {}", e.message);
                return;
            }
        };
        let name = cleaned(&answer);
        let kind = kind_of(&answer);
        let Some(core) = core.upgrade() else { return };
        let Ok((named, kinded)) = core
            .sessions()
            .find(&session, |s| s.suggested(name.clone(), kind.to_owned()))
        else {
            return;
        };
        if named {
            core.sink().emit(AgentsEvent::Renamed {
                session: session.clone(),
                title: name,
            });
        }
        if kinded {
            core.sink().emit(AgentsEvent::Kind {
                session,
                kind: kind.to_owned(),
            });
        }
    });
}

/// The kind on the answer's second line, "other" for a word not in `TASK_KINDS`.
fn kind_of(answer: &str) -> &'static str {
    let word = answer
        .lines()
        .filter(|l| !l.trim().is_empty())
        .nth(1)
        .unwrap_or("");
    let word = word
        .trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_ascii_lowercase();
    TASK_KINDS
        .iter()
        .find(|k| **k == word)
        .copied()
        .unwrap_or("other")
}

/// The answer's first line, without quotes or a full stop.
fn cleaned(answer: &str) -> String {
    let name = title(answer);
    let name = name.trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | '“' | '”' | '`'));
    name.trim_end_matches(['.', '。']).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::{cleaned, kind_of};

    #[test]
    fn the_kind_is_the_second_line_when_it_is_one_of_the_list() {
        assert_eq!(kind_of("Fix the login page\nbug"), "bug");
        assert_eq!(kind_of("Fix the login page\n\n  \"Tests.\""), "tests");
        assert_eq!(kind_of("Fix the login page\nsomething"), "other");
        assert_eq!(kind_of("Fix the login page"), "other");
    }

    #[test]
    fn a_name_is_one_line_without_quotes_or_a_full_stop() {
        assert_eq!(
            cleaned("\"Fix the login page.\"\nmore"),
            "Fix the login page"
        );
        assert_eq!(cleaned("  Add dark mode  "), "Add dark mode");
        assert_eq!(cleaned("\n\n"), "");
    }
}
