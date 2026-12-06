//! `shell.*`: commands the person runs with `!` from a task's reply box or
//! the project Coordinator's box (`docs/specs/person-commands.md`). They run
//! in the task's (or the project's) folder, in its sandbox where there is
//! one, and their output goes to the agent with the person's next message.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

/// Whose runs: a task's session, or the project Coordinator's conversation
/// (the project's own folder). On the wire, one `session` or one `project`
/// field.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RunsAt {
    Session { session: SessionId },
    Project { project: ProjectId },
}

/// Numbered by the core, increasing while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RunId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ShellRequest {
    /// Runs `command` in the session's work dir, in its sandbox where there is one. Answers
    /// `shell.run` at once; the run reports with events.
    #[serde(rename = "shell.run")]
    Run {
        #[serde(flatten)]
        at: RunsAt,
        command: String,
    },
    /// Kills a running command. Answers `ok`; nothing for one that ended.
    #[serde(rename = "shell.stop")]
    Stop {
        #[serde(flatten)]
        at: RunsAt,
        run: RunId,
    },
    /// Keeps a run's output from the agent. Answers `ok`; `conflict` once
    /// it was sent.
    #[serde(rename = "shell.leave_out")]
    LeaveOut {
        #[serde(flatten)]
        at: RunsAt,
        run: RunId,
    },
    /// The runs there, oldest first. Answers `shell.runs`.
    #[serde(rename = "shell.list")]
    List {
        #[serde(flatten)]
        at: RunsAt,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ShellResponse {
    #[serde(rename = "shell.run")]
    Run(RunInfo),
    #[serde(rename = "shell.runs")]
    Runs { runs: Vec<RunInfo> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ShellEvent {
    /// New lines of a running command: stdout and stderr merged, without
    /// line endings.
    #[serde(rename = "shell.output")]
    Output {
        #[serde(flatten)]
        at: RunsAt,
        run: RunId,
        lines: Vec<String>,
    },
    /// A run's state or `to_agent` changed; carries the whole run.
    #[serde(rename = "shell.changed")]
    Changed(RunInfo),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunInfo {
    pub id: RunId,
    #[serde(flatten)]
    pub at: RunsAt,
    pub command: String,
    pub state: RunState,
    /// The last lines of its output.
    pub lines: Vec<String>,
    /// Lines dropped from the start of `lines`.
    #[serde(default)]
    pub dropped: u64,
    /// The transcript's `seq` when it started (in the Coordinator's
    /// conversation, its last line's id): it shows after that message.
    pub after_seq: u64,
    pub started_ms: u64,
    pub to_agent: ToAgent,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum RunState {
    Running,
    Ended { end: RunEnd, ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunEnd {
    /// It exited with `code`; `None` when a signal ended it.
    Exited { code: Option<i32> },
    /// The person stopped it.
    Stopped,
    /// It ran longer than the limit and was killed.
    TimedOut { after_s: u64 },
    /// It could not start: no sandbox here, or the sandbox refused it.
    NotRun { reason: String },
}

/// Whether a run's output goes to the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToAgent {
    /// With the person's next message, once it ended.
    Waits,
    Sent,
    LeftOut,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let s = || RunsAt::Session {
            session: SessionId("s1".into()),
        };
        let p = || RunsAt::Project {
            project: ProjectId("p1".into()),
        };
        let run = RunInfo {
            id: RunId(3),
            at: s(),
            command: "pnpm test auth".into(),
            state: RunState::Ended {
                end: RunEnd::Exited { code: Some(1) },
                ms: 4200,
            },
            lines: vec!["Tests  1 failed".into()],
            dropped: 12,
            after_seq: 7,
            started_ms: 1_700_000_000_000,
            to_agent: ToAgent::Waits,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Shell(ShellRequest::Run { at: s(), command: "ls".into() }),
                Request::Shell(ShellRequest::Stop { at: s(), run: RunId(3) }),
                Request::Shell(ShellRequest::LeaveOut { at: s(), run: RunId(3) }),
                Request::Shell(ShellRequest::List { at: s() }),
                Request::Shell(ShellRequest::Run { at: p(), command: "git status".into() }),
                Request::Shell(ShellRequest::List { at: p() }),
            ],
            "responses": [
                Response::Shell(ShellResponse::Run(run.clone())),
                Response::Shell(ShellResponse::Runs { runs: vec![run.clone()] }),
            ],
            "events": [
                Event::from(ShellEvent::Output { at: s(), run: RunId(3), lines: vec!["ok".into()] }),
                Event::from(ShellEvent::Changed(RunInfo {
                    state: RunState::Running,
                    to_agent: ToAgent::Waits,
                    ..run.clone()
                })),
                Event::from(ShellEvent::Changed(RunInfo {
                    state: RunState::Ended { end: RunEnd::NotRun { reason: "no sandbox".into() }, ms: 0 },
                    to_agent: ToAgent::LeftOut,
                    ..run.clone()
                })),
                Event::from(ShellEvent::Changed(RunInfo {
                    state: RunState::Ended { end: RunEnd::TimedOut { after_s: 3600 }, ms: 3_600_000 },
                    to_agent: ToAgent::Sent,
                    ..run.clone()
                })),
                Event::from(ShellEvent::Output { at: p(), run: RunId(4), lines: vec!["M a.rs".into()] }),
                Event::from(ShellEvent::Changed(RunInfo { at: p(), ..run })),
            ],
        }));
    }
}
