//! `coordinator.*`: the person's conversation with the Coordinator, one per
//! project (`docs/specs/redesign-list.md`). What the person told it, and the
//! task each message started; kept across restarts.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::orchestration::TaskId;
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
    /// The person's message: the prompt of the task it starts.
    You { text: String },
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// Oldest first; the last 500.
    pub entries: Vec<Entry>,
    /// The Coordinator's lines written since the person last read it.
    pub unread: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum CoordinatorRequest {
    /// The conversation so far. A message is sent with `orchestration.start`
    /// and `from_coordinator`.
    #[serde(rename = "coordinator.history")]
    History { project: ProjectId },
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
            ],
            "responses": [Response::Coordinator(CoordinatorResponse::History(Thread {
                entries: vec![you, started.clone(), failed],
                unread: 2,
            }))],
            "events": [
                Event::from(CoordinatorEvent::Message {
                    project: project.clone(),
                    entry: Some(started),
                    unread: 1,
                }),
                Event::from(CoordinatorEvent::Message { project, entry: None, unread: 0 }),
            ],
        }));
    }
}
