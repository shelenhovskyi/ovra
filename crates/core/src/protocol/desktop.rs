//! `desktop.*`: desktop apps an agent launched and drives
//! (`docs/specs/desktop-apps.md`). Agents use them through their IDE tools
//! (`Core::desktop_launch` and the rest); the person sees and stops them
//! through these requests.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

/// One launched app, numbered by the core.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DesktopAppId(pub String);

/// How Ovra drives it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopKind {
    /// Electron or WebView2, over the DevTools protocol.
    Web,
    /// A native Mac app, through Accessibility.
    Native,
}

/// A running app.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopAppInfo {
    pub id: DesktopAppId,
    pub project: ProjectId,
    /// The session that launched it.
    pub session: SessionId,
    /// The program's file name.
    pub name: String,
    pub kind: DesktopKind,
    pub started_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum DesktopRequest {
    /// The project's running apps. Answers `desktop.list`.
    #[serde(rename = "desktop.list")]
    List { project: ProjectId },
    /// Closes an app: the person's Stop. Answers `ok`; an unknown id is
    /// `not_found`.
    #[serde(rename = "desktop.close")]
    Close {
        project: ProjectId,
        id: DesktopAppId,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum DesktopResponse {
    #[serde(rename = "desktop.list")]
    List(Vec<DesktopAppInfo>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum DesktopEvent {
    /// An app of the project started or ended.
    #[serde(rename = "desktop.changed")]
    Changed { project: ProjectId },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let project = || ProjectId("p".into());
        let id = || DesktopAppId("1".into());
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Desktop(DesktopRequest::List { project: project() }),
                Request::Desktop(DesktopRequest::Close { project: project(), id: id() }),
            ],
            "responses": [Response::Desktop(DesktopResponse::List(vec![DesktopAppInfo {
                id: id(),
                project: project(),
                session: SessionId("s".into()),
                name: "Notes.app".into(),
                kind: DesktopKind::Native,
                started_ms: 5,
            }]))],
            "events": [Event::Desktop(DesktopEvent::Changed { project: project() })],
        }));
    }
}
