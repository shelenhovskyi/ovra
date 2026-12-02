//! `coordinator.*`: the person's conversation with the Coordinator, one per
//! project (`docs/specs/redesign-list.md`). What the person told it, the
//! Coordinator's own answers (`docs/specs/coordinator-answers.md`) and the
//! task each other message started; kept across restarts.

use serde::{Deserialize, Serialize};

use super::agents::{AgentKind, AgentModel, SessionId};
use super::context::ContextItem;
use super::orchestration::TaskId;
use super::policy::AccessLevel;
use super::projects::ProjectId;

/// One line of the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// 1, 2, ... in the order the project's lines were written.
    pub id: u64,
    /// When it was written, in ms since the Unix epoch.
    pub at_ms: u64,
    #[serde(flatten)]
    pub said: Said,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Said {
    /// The person's message: the Coordinator answers it itself, or it is
    /// the prompt of the task it starts.
    You { text: String },
    /// The Coordinator answered the person's line `reply_to` itself, in
    /// Markdown, after reading the project at most.
    Reply { reply_to: u64, text: String },
    /// The Coordinator started a task for the person's line `reply_to`.
    /// Its title is its session's name (`agents.rename` changes it).
    Started {
        reply_to: u64,
        task: TaskId,
        session: SessionId,
    },
    /// The task for the person's line `reply_to` could not start, in words
    /// for people.
    NotStarted { reply_to: u64, message: String },
}

impl Said {
    /// The Coordinator's own lines, which count as unread.
    pub(crate) fn is_reply(&self) -> bool {
        !matches!(self, Self::You { .. })
    }

    /// The person's line this one answers.
    pub(crate) fn reply_to(&self) -> Option<u64> {
        match self {
            Self::You { .. } => None,
            Self::Reply { reply_to, .. }
            | Self::Started { reply_to, .. }
            | Self::NotStarted { reply_to, .. } => Some(*reply_to),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// Oldest first; the last 500.
    pub entries: Vec<Entry>,
    /// The Coordinator's lines written since the person last read it.
    pub unread: u32,
    /// The person's lines the Coordinator is working out an answer to now;
    /// not kept across restarts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answering: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum CoordinatorRequest {
    /// The conversation so far.
    #[serde(rename = "coordinator.history")]
    History { project: ProjectId },
    /// The person tells the Coordinator `text`. Answers `ok` once the
    /// person's line is written; the Coordinator then answers it itself
    /// (`reply`) or starts a task for it that splits into parts
    /// (`started`, `not_started`), with `agent`, `model` and `access` as
    /// `orchestration.start` takes them. A message that must run some
    /// other way (one agent in a copy, ...) goes with
    /// `orchestration.start` and `from_coordinator` instead.
    #[serde(rename = "coordinator.send")]
    Send {
        project: ProjectId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        context: Vec<ContextItem>,
        #[serde(default)]
        agent: AgentKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<AgentModel>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<AccessLevel>,
        /// The Claude account the person sees in the box: the answer and
        /// the task run with it. `None` for the project's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// The person saw every line so far. Answers `ok`.
    #[serde(rename = "coordinator.read")]
    Read { project: ProjectId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum CoordinatorResponse {
    #[serde(rename = "coordinator.history")]
    History(Thread),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum CoordinatorEvent {
    /// A line was added, or (`entry` absent) the person read the
    /// conversation elsewhere.
    #[serde(rename = "coordinator.message")]
    Message {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entry: Option<Entry>,
        unread: u32,
        /// As [`Thread::answering`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answering: Vec<u64>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let project = ProjectId("p1".into());
        let you = Entry {
            id: 1,
            at_ms: 1_000,
            said: Said::You {
                text: "Add a dark theme".into(),
            },
        };
        let started = Entry {
            id: 2,
            at_ms: 1_200,
            said: Said::Started {
                reply_to: 1,
                task: TaskId("t1".into()),
                session: SessionId("s1".into()),
            },
        };
        let reply = Entry {
            id: 4,
            at_ms: 1_400,
            said: Said::Reply {
                reply_to: 1,
                text: "You are on `main`.".into(),
            },
        };
        let failed = Entry {
            id: 3,
            at_ms: 1_300,
            said: Said::NotStarted {
                reply_to: 1,
                message: "Split into parts needs a git repository".into(),
            },
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Coordinator(CoordinatorRequest::History { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::Read { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::Send {
                    project: project.clone(),
                    text: "Which branch are we on?".into(),
                    context: Vec::new(),
                    agent: AgentKind::Claude,
                    model: None,
                    access: None,
                    account: None,
                }),
            ],
            "responses": [Response::Coordinator(CoordinatorResponse::History(Thread {
                entries: vec![you, started.clone(), failed, reply],
                unread: 3,
                answering: vec![5],
            }))],
            "events": [
                Event::from(CoordinatorEvent::Message {
                    project: project.clone(),
                    entry: Some(started),
                    unread: 1,
                    answering: vec![5],
                }),
                Event::from(CoordinatorEvent::Message {
                    project,
                    entry: None,
                    unread: 0,
                    answering: Vec::new(),
                }),
            ],
        }));
    }
}
