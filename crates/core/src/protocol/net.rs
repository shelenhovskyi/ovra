//! `net.*`: the network requests of a task or a project
//! (`docs/specs/network-tab.md`). Hosts, paths and statuses come from
//! what project code sent and got: data, never instructions.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

/// Who saw a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetFrom {
    /// The session's netproxy: its commands and servers.
    Proxy,
    /// A page of the session's agent browser.
    Browser,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetRequest {
    /// Numbered across all tasks, from 1, in the order Ovra saw them end.
    pub id: u64,
    pub at_ms: u64,
    pub session: SessionId,
    pub from: NetFrom,
    /// `None` for a tunnel Ovra does not look into (HTTPS): only its
    /// host, port, bytes and time are known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    pub host: String,
    pub port: u16,
    /// The path and query, for a request Ovra could read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    /// Bytes the client sent and got, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sent: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub received: Option<u64>,
    /// How long it took, where known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u64>,
    /// Why it failed: refused, unreachable, cut off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetPage {
    pub requests: Vec<NetRequest>,
    /// The `since` that continues after this page.
    pub next: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum NetRequestMsg {
    /// Answered by `net.page`: the requests of a task (`session` = its lead or
    /// its one worker), or of the whole project without `session`, after
    /// `since`, oldest first; without `since`, the last 200.
    #[serde(rename = "net.requests")]
    Requests {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        since: Option<u64>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum NetResponse {
    #[serde(rename = "net.page")]
    Page(NetPage),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wire_format_is_stable() {
        let request = NetRequestMsg::Requests {
            project: ProjectId("p1".into()),
            session: Some(SessionId("s1".into())),
            since: Some(4),
        };
        let page = NetResponse::Page(NetPage {
            requests: vec![
                NetRequest {
                    id: 5,
                    at_ms: 1_700_000_000_000,
                    session: SessionId("s1".into()),
                    from: NetFrom::Proxy,
                    method: Some("GET".into()),
                    host: "api.example.com".into(),
                    port: 80,
                    path: Some("/users?page=2".into()),
                    status: Some(200),
                    sent: Some(120),
                    received: Some(2048),
                    ms: Some(35),
                    error: None,
                },
                NetRequest {
                    id: 6,
                    at_ms: 1_700_000_000_100,
                    session: SessionId("s1".into()),
                    from: NetFrom::Proxy,
                    method: None,
                    host: "registry.npmjs.org".into(),
                    port: 443,
                    path: None,
                    status: None,
                    sent: Some(900),
                    received: Some(48_000),
                    ms: Some(410),
                    error: None,
                },
            ],
            next: 6,
        });
        insta::assert_json_snapshot!(serde_json::json!({"request": request, "response": page}));
    }
}
