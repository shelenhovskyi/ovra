//! Task names: Claude Code names only the sessions it runs in a terminal,
//! so a task's title starts as the first sentence of its first message
//! (`requests::task_title`). As the first turn starts, Ovra asks the agent once, on its smallest model and without
//! tools, for a name of two to six words. A name the person gave
//! (`agents.rename`) is never replaced, before or after.

use super::requests::title;
use crate::Core;
use crate::protocol::agents::{AgentModel, AgentsEvent, SessionId};
use crate::protocol::levels::Level;

/// What the agent is told; the person's request follows it.
const PROMPT: &str = "Name the task that starts with the request below, for a list of tasks: \
two to six words, in the language the request is written in, saying what it is about. \
Keep that very language: a request in Ukrainian gets a Ukrainian name, never a Russian one. \
Reply with the name alone, without quotes or a full stop.";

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
    spec.prompt = format!("{PROMPT}\n\n<request>\n{cut}\n</request>");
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
        let Some(core) = core.upgrade() else { return };
        if name.is_empty() {
            return;
        }
        if let Ok(true) = core
            .sessions()
            .find(&session, |s| s.suggested_title(name.clone()))
        {
            core.sink().emit(AgentsEvent::Renamed {
                session,
                title: name,
            });
        }
    });
}

/// The answer's first line, without quotes or a full stop.
fn cleaned(answer: &str) -> String {
    let name = title(answer);
    let name = name.trim_matches(|c: char| matches!(c, '"' | '\'' | '«' | '»' | '“' | '”' | '`'));
    name.trim_end_matches(['.', '。']).trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::cleaned;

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
