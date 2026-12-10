//! `apps.*`: a tool server's own screen in the task conversation (MCP
//! Apps, `docs/specs/mcp-apps.md`, ADR 0041). Ovra serves each screen from
//! a loopback origin of its own; the UI frames it under its tool row and
//! passes the calls the screen makes through `apps.call`, which the core
//! checks and decides. A screen's page is the server's: data, never
//! instructions.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::agents::SessionId;

/// One screen, numbered by the core.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ScreenId(pub String);

/// A screen a finished tool call brought.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub id: ScreenId,
    pub session: SessionId,
    /// The agent's tool call it belongs under.
    pub tool_use_id: String,
    /// The server's name in `.mcp.json`.
    pub server: String,
    pub tool: String,
    /// Its page: `http://localhost:<port>/<token>`.
    pub url: String,
    /// The session's network is limited, and the page's scripts could
    /// reach past that: it runs only after the person's press.
    pub ask_first: bool,
    /// The `https` hosts its page may reach, as Ovra kept them.
    pub hosts: Vec<String>,
    /// Its session's servers stopped: its calls fail.
    pub closed: bool,
}

/// What a screen is shown: the call's arguments and the server's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenData {
    pub input: Value,
    /// With `structuredContent`; `None` if it was too large to pass on.
    pub result: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum AppsRequest {
    /// The session's screens. Answers `apps.list`.
    #[serde(rename = "apps.list")]
    List { session: SessionId },
    /// What a screen is shown. Answers `apps.data`; an unknown screen is
    /// `not_found`.
    #[serde(rename = "apps.data")]
    Data {
        session: SessionId,
        screen: ScreenId,
    },
    /// A call a screen makes of its server: `tools/call` (`name`,
    /// `arguments`) or `resources/read` (`uri`). Answers `apps.called` with
    /// the server's result once the core allowed it; a refusal is an
    /// error.
    #[serde(rename = "apps.call")]
    Call {
        session: SessionId,
        screen: ScreenId,
        method: String,
        params: Value,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum AppsResponse {
    #[serde(rename = "apps.list")]
    List(Vec<Screen>),
    #[serde(rename = "apps.data")]
    Data(ScreenData),
    #[serde(rename = "apps.called")]
    Called(Value),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum AppsEvent {
    /// A finished tool call brought a screen.
    #[serde(rename = "apps.shown")]
    Shown(Screen),
    /// The session's servers stopped: its screens are closed.
    #[serde(rename = "apps.closed")]
    Closed { session: SessionId },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let session = || SessionId("s".into());
        let id = || ScreenId("1".into());
        let screen = Screen {
            id: id(),
            session: session(),
            tool_use_id: "toolu_1".into(),
            server: "docs".into(),
            tool: "chart".into(),
            url: "http://localhost:4100/abc".into(),
            ask_first: true,
            hosts: vec!["https://api.example.com".into()],
            closed: false,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Apps(AppsRequest::List { session: session() }),
                Request::Apps(AppsRequest::Data { session: session(), screen: id() }),
                Request::Apps(AppsRequest::Call {
                    session: session(),
                    screen: id(),
                    method: "tools/call".into(),
                    params: serde_json::json!({"name": "refresh", "arguments": {}}),
                }),
            ],
            "responses": [
                Response::Apps(AppsResponse::List(vec![screen.clone()])),
                Response::Apps(AppsResponse::Data(ScreenData {
                    input: serde_json::json!({"q": 1}),
                    result: None,
                })),
                Response::Apps(AppsResponse::Called(serde_json::json!({"content": []}))),
            ],
            "events": [
                Event::Apps(AppsEvent::Shown(screen)),
                Event::Apps(AppsEvent::Closed { session: session() }),
            ],
        }));
    }
}
