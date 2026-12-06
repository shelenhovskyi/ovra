//! `tunnels.*`: public links to the project's dev servers through the
//! person's own `cloudflared` or `ngrok` (`docs/specs/tunnels.md`). Agents
//! open them with their IDE tools (`Core::tunnel_open`); the person sees
//! and stops them in the Preview tab through these requests.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;
use super::servers::ServerId;

/// One public link, numbered by the core.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TunnelId(pub String);

/// An open public link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TunnelInfo {
    pub id: TunnelId,
    pub project: ProjectId,
    pub server: ServerId,
    /// The server's name in `.ovra/servers.json`.
    pub name: String,
    /// The public `https://` address.
    pub url: String,
    /// The session that opened it.
    pub session: SessionId,
    pub opened_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum TunnelsRequest {
    /// The project's open links. Answers `tunnels.list`.
    #[serde(rename = "tunnels.list")]
    List { project: ProjectId },
    /// Closes a link: the person's Stop. Answers `ok`; an unknown id is
    /// `not_found`.
    #[serde(rename = "tunnels.close")]
    Close { project: ProjectId, id: TunnelId },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum TunnelsResponse {
    #[serde(rename = "tunnels.list")]
    List(Vec<TunnelInfo>),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum TunnelsEvent {
    /// A link of the project opened or closed.
    #[serde(rename = "tunnels.changed")]
    Changed { project: ProjectId },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let project = || ProjectId("p".into());
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Tunnels(TunnelsRequest::List { project: project() }),
                Request::Tunnels(TunnelsRequest::Close { project: project(), id: TunnelId("1".into()) }),
            ],
            "responses": [Response::Tunnels(TunnelsResponse::List(vec![TunnelInfo {
                id: TunnelId("1".into()),
                project: project(),
                server: ServerId("p/web".into()),
                name: "web".into(),
                url: "https://quiet-fox.trycloudflare.com".into(),
                session: SessionId("s".into()),
                opened_ms: 5,
            }]))],
            "events": [Event::Tunnels(TunnelsEvent::Changed { project: project() })],
        }));
    }
}
