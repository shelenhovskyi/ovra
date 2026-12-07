//! `debug.*`: where agents' debuggers stand (`docs/specs/debugger.md`), for
//! the editor's marks: each breakpoint, and the line a program stopped at.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum DebugRequest {
    /// The marks of the project's agents that debug now.
    #[serde(rename = "debug.marks")]
    Marks { project: ProjectId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum DebugResponse {
    #[serde(rename = "debug.marks")]
    Marks { marks: Vec<DebugMark> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum DebugEvent {
    /// An agent of the project placed or took away a breakpoint, its
    /// program stopped, went on or ended.
    #[serde(rename = "debug.changed")]
    Changed { project: ProjectId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DebugMark {
    pub session: SessionId,
    /// Relative to the session's folder, `/` between parts.
    pub file: String,
    /// From 1.
    pub line: u64,
    /// The program stands stopped here; otherwise a breakpoint.
    pub stopped: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let project = ProjectId("p1".into());
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [Request::Debug(DebugRequest::Marks { project: project.clone() })],
            "responses": [Response::Debug(DebugResponse::Marks {
                marks: vec![DebugMark {
                    session: SessionId("s1".into()),
                    file: "src/cart.py".into(),
                    line: 42,
                    stopped: true,
                }],
            })],
            "events": [Event::from(DebugEvent::Changed { project })],
        }));
    }
}
