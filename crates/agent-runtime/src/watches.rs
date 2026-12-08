//! Which background tasks are the agent's watches: its `Monitor` tool sets
//! one to wake it on an event. Claude Code lists a command watch as a
//! `local_bash` task like any background command, so the runtime tells them
//! apart by the `Monitor` calls it saw: the task's id in the call's result,
//! or the call's description.

use std::collections::HashMap;

use ovra_core::protocol::agents::{AgentMessage, BackgroundKind};
use ovra_core::services::BackgroundTask;

/// The `Monitor` calls of a session.
#[derive(Debug, Default)]
pub(crate) struct Watches {
    /// Calls not answered yet: their description, by tool use id.
    calls: HashMap<String, String>,
    /// Descriptions of the watches it set.
    descriptions: Vec<String>,
    /// What their calls answered: the watch's task id is in it.
    results: Vec<String>,
}

/// More is not kept: old watches have long ended.
const KEPT: usize = 64;

impl Watches {
    /// Notes a `Monitor` call or its result.
    pub(crate) fn note(&mut self, message: &AgentMessage) {
        match message {
            AgentMessage::ToolUse {
                id, name, input, ..
            } if name == "Monitor" => {
                let description = input
                    .get("description")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_owned();
                self.calls.insert(id.clone(), description);
            }
            AgentMessage::ToolResult {
                tool_use_id,
                output,
                is_error,
                ..
            } => {
                if let Some(description) = self.calls.remove(tool_use_id)
                    && !is_error
                {
                    keep(&mut self.descriptions, description);
                    keep(&mut self.results, output.clone());
                }
            }
            _ => {}
        }
    }

    /// `tasks` with each command that is one of the agent's watches marked so.
    pub(crate) fn mark(&self, mut tasks: Vec<BackgroundTask>) -> Vec<BackgroundTask> {
        for task in &mut tasks {
            let watch = task.kind == BackgroundKind::Command
                && (self.results.iter().any(|r| r.contains(task.id.as_str()))
                    || self.described(task.description.trim()));
            if watch {
                task.kind = BackgroundKind::Watch;
            }
        }
        tasks
    }
}

impl Watches {
    /// A watch set, or being set (its task can be listed before the call
    /// answers), has this description.
    fn described(&self, description: &str) -> bool {
        !description.is_empty()
            && self
                .descriptions
                .iter()
                .chain(self.calls.values())
                .any(|d| d == description)
    }
}

fn keep(list: &mut Vec<String>, item: String) {
    if list.len() == KEPT {
        list.remove(0);
    }
    list.push(item);
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn task(id: &str, description: &str) -> BackgroundTask {
        BackgroundTask {
            id: id.into(),
            description: description.into(),
            kind: BackgroundKind::Command,
        }
    }

    fn call(id: &str, name: &str, description: &str) -> AgentMessage {
        AgentMessage::ToolUse {
            id: id.into(),
            name: name.into(),
            input: json!({"description": description, "command": "until ! pgrep -f x; do sleep 10; done"}),
            call: Default::default(),
            parent: None,
        }
    }

    fn result(id: &str, output: &str, is_error: bool) -> AgentMessage {
        AgentMessage::ToolResult {
            tool_use_id: id.into(),
            output: output.into(),
            is_error,
            parent: None,
        }
    }

    #[test]
    fn a_monitor_task_is_a_watch_and_a_background_command_is_not() {
        let mut watches = Watches::default();
        watches.note(&call("t1", "Monitor", "device builds finished"));
        watches.note(&result(
            "t1",
            "Monitor started (task b1c2b1bmq, timeout 1800000ms).",
            false,
        ));
        watches.note(&call("t2", "Monitor", "full test run finished"));
        watches.note(&result("t2", "Started.", false));
        watches.note(&call("t3", "Bash", "device builds finished too"));
        watches.note(&result(
            "t3",
            "Command running in background with ID: b9f4fmrp8",
            false,
        ));
        watches.note(&call("t5", "Monitor", "listed before its answer"));
        watches.note(&call("t4", "Monitor", "refused"));
        watches.note(&result("t4", "b0ei0yjzx", true));
        let kinds: Vec<_> = watches
            .mark(vec![
                task("b1c2b1bmq", "something else"),
                task("bh5n62bot", "full test run finished"),
                task("b9f4fmrp8", "device builds finished too"),
                task("b0ei0yjzx", "refused"),
                task("a1", ""),
                task("b5", "listed before its answer"),
            ])
            .into_iter()
            .map(|t| t.kind)
            .collect();
        assert_eq!(
            kinds,
            [
                BackgroundKind::Watch,
                BackgroundKind::Watch,
                BackgroundKind::Command,
                BackgroundKind::Command,
                BackgroundKind::Command,
                BackgroundKind::Watch,
            ]
        );
    }
}
