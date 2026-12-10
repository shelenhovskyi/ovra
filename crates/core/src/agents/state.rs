//! The session state machine. Runtimes report states as they see them; the
//! core keeps only changes that make sense, so the UI never shows a session
//! leaving `stopped`, or `idle` while a permission request waits.

use crate::protocol::agents::{Activity, AgentMessage, AgentStatus};

/// Whether a session may go from `from` to `to`. A queued session has no
/// process to report anything; the core starts it (`starting`) itself. Pending permission requests
/// are checked by the caller: while any waits, only `waiting_for_approval`
/// and the end states apply.
pub(crate) fn allowed(from: &AgentStatus, to: &AgentStatus) -> bool {
    use AgentStatus::{Failed, Idle, Starting, Stopped, WaitingForApproval, Working};
    match (from, to) {
        (Stopped | Failed { .. }, _) => false,
        (_, Stopped | Failed { .. }) => true,
        (Starting, Working | WaitingForApproval | Idle)
        | (Working, WaitingForApproval | Idle)
        | (WaitingForApproval, Working)
        | (Idle, Working | WaitingForApproval) => true,
        _ => false,
    }
}

/// The most calls without a result [`Doing`] remembers; an agent that
/// never reports results cannot grow it.
const MAX_OPEN: usize = 32;

/// What a session is doing now (`SessionInfo::activity`): the tool calls
/// of its running turn that have no result yet, oldest first. The last
/// one is shown, as the transcript's live line does.
#[derive(Debug, Default)]
pub(crate) struct Doing {
    open: Vec<(String, Activity)>,
    /// What is shown changed since clients were last told.
    changed: bool,
}

impl Doing {
    /// Takes in a message of the transcript.
    pub(crate) fn see(&mut self, message: &AgentMessage) {
        let before = self.open.last().map(|(id, _)| id.clone());
        match message {
            AgentMessage::ToolUse { id, name, call, .. } => {
                if self.open.len() == MAX_OPEN {
                    self.open.remove(0);
                }
                let (name, call) = (name.clone(), call.clone());
                self.open.push((id.clone(), Activity { name, call }));
            }
            AgentMessage::ToolResult { tool_use_id, .. } => {
                self.open.retain(|(id, _)| id != tool_use_id);
            }
            // The turn is over, or a new one starts.
            AgentMessage::TurnEnd { .. }
            | AgentMessage::Interrupted
            | AgentMessage::UserText { .. } => self.open.clear(),
            _ => {}
        }
        self.changed |= before != self.open.last().map(|(id, _)| id.clone());
    }

    /// The session moved to `status`: only a turn that runs does anything.
    pub(crate) fn status(&mut self, status: &AgentStatus) {
        if !in_turn(status) {
            self.open.clear();
        }
        // The status event carries what is shown now.
        self.changed = false;
    }

    /// What a session in `status` shows.
    pub(crate) fn now(&self, status: &AgentStatus) -> Option<Box<Activity>> {
        let (_, activity) = self.open.last().filter(|_| in_turn(status))?;
        Some(Box::new(activity.clone()))
    }

    /// Whether what is shown changed since this was last asked or the
    /// status last changed.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
}

fn in_turn(status: &AgentStatus) -> bool {
    matches!(
        status,
        AgentStatus::Working | AgentStatus::WaitingForApproval
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::{ToolCall, ToolKind, TurnUsage};

    fn used(id: &str, command: &str) -> AgentMessage {
        AgentMessage::ToolUse {
            id: id.into(),
            name: "Bash".into(),
            input: serde_json::json!({"command": command, "secret": "never shown"}),
            call: ToolCall {
                kind: ToolKind::Execute,
                command: Some(command.into()),
                ..ToolCall::default()
            },
            parent: None,
        }
    }

    fn result(id: &str) -> AgentMessage {
        AgentMessage::ToolResult {
            tool_use_id: id.into(),
            output: String::new(),
            is_error: false,
            parent: None,
        }
    }

    #[test]
    fn doing_is_the_latest_call_without_a_result_and_ends_with_the_turn() {
        let working = AgentStatus::Working;
        let mut doing = Doing::default();
        let mut lines = Vec::new();
        let mut step = |what: &str, doing: &mut Doing, status: &AgentStatus| {
            let now = doing.now(status).and_then(|a| a.call.command);
            let told = doing.take_changed();
            lines.push(format!("{what}: {now:?}, told {told}"));
        };
        doing.see(&used("t1", "ls"));
        step("a call", &mut doing, &working);
        doing.see(&used("t2", "cat a"));
        step("a second call beside it", &mut doing, &working);
        doing.see(&result("t1"));
        step("the first one's result", &mut doing, &working);
        step(
            "asking about it",
            &mut doing,
            &AgentStatus::WaitingForApproval,
        );
        step("read while idle", &mut doing, &AgentStatus::Idle);
        doing.see(&result("t2"));
        step("its result", &mut doing, &working);
        doing.see(&used("t3", "sleep 1"));
        doing.see(&AgentMessage::TurnEnd {
            usage: TurnUsage::default(),
            point: None,
        });
        step("a turn that ended in a call", &mut doing, &working);
        doing.see(&used("t4", "make"));
        doing.status(&AgentStatus::Failed {
            message: "x".into(),
        });
        step("a failure in a call", &mut doing, &working);
        insta::assert_snapshot!(lines.join("\n"), @r#"
        a call: Some("ls"), told true
        a second call beside it: Some("cat a"), told true
        the first one's result: Some("cat a"), told false
        asking about it: Some("cat a"), told false
        read while idle: None, told false
        its result: None, told true
        a turn that ended in a call: None, told true
        a failure in a call: None, told false
        "#);
    }

    #[test]
    fn doing_forgets_the_oldest_of_too_many_open_calls() {
        let mut doing = Doing::default();
        for n in 0..=MAX_OPEN {
            doing.see(&used(&format!("t{n}"), "x"));
        }
        assert_eq!(doing.open.len(), MAX_OPEN);
        assert_eq!(doing.open[0].0, "t1");
    }

    #[test]
    fn transitions() {
        use AgentStatus::{
            Idle, Preparing, Queued, Starting, Stopped, WaitingForApproval, Working,
        };
        let failed = AgentStatus::Failed {
            message: "x".into(),
        };
        let all = [
            Queued,
            Preparing,
            Starting,
            Working,
            WaitingForApproval,
            Idle,
            Stopped,
            failed.clone(),
        ];
        let table: Vec<String> = all
            .iter()
            .map(|from| {
                let to: Vec<String> = all
                    .iter()
                    .filter(|to| allowed(from, to))
                    .map(|to| format!("{to:?}"))
                    .collect();
                let to = if to.is_empty() {
                    "none".to_owned()
                } else {
                    to.join(", ")
                };
                format!("{from:?} -> {to}")
            })
            .collect();
        insta::assert_snapshot!(table.join("\n"), @r#"
        Queued -> Stopped, Failed { message: "x" }
        Preparing -> Stopped, Failed { message: "x" }
        Starting -> Working, WaitingForApproval, Idle, Stopped, Failed { message: "x" }
        Working -> WaitingForApproval, Idle, Stopped, Failed { message: "x" }
        WaitingForApproval -> Working, Stopped, Failed { message: "x" }
        Idle -> Working, WaitingForApproval, Stopped, Failed { message: "x" }
        Stopped -> none
        Failed { message: "x" } -> none
        "#);
    }
}
