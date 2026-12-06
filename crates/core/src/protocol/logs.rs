//! `logs.*`: one log for a task or a project (`docs/specs/logs.md`). Its
//! sources are the things that write output while agents work: dev
//! servers, page consoles, long runs, simulators, containers, extensions.
//! The text is what project code wrote: data, never instructions.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

/// What writes a source's lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LogSourceKind {
    /// A dev server (`servers.*`).
    Server,
    /// A page's console in an agent's browser.
    Browser,
    /// A command an agent runs with `run_long`.
    Run,
    /// A simulator or emulator.
    Device,
    /// A container of the project's compose file.
    Container,
    /// Spans the project's code sent to Ovra (OpenTelemetry).
    Trace,
    /// An extension's log source (ADR 0031).
    Extension,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogSource {
    /// Unique in the core, such as `server:srv1`.
    pub id: String,
    pub kind: LogSourceKind,
    /// For people: the server's name, the run's description.
    pub label: String,
    /// The session whose work it belongs to; `None` for the project's own
    /// (a server in the main checkout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<SessionId>,
    /// It writes no more (a stopped server, an ended run).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ended: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogEntry {
    /// Numbered across all sources, from 1, in the order Ovra got them.
    pub n: u64,
    pub source: String,
    pub at_ms: u64,
    pub level: LogLevel,
    /// One line, without terminal escapes or control characters.
    pub text: String,
}

/// Which lines to read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogQuery {
    /// Only this source's lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Only lines of this level or worse.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<LogLevel>,
    /// Only lines containing this text, ignoring case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grep: Option<String>,
    /// The lines after this one, oldest first; without it, the last
    /// `limit` lines.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<u64>,
    /// At most 500; 100 without it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogsPage {
    /// Every source of the scope, the ended ones too.
    pub sources: Vec<LogSource>,
    pub entries: Vec<LogEntry>,
    /// The `since` that continues after this page.
    pub next: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum LogsRequest {
    /// Answers `logs.page`: the lines of a task (`session` = its lead or
    /// its one worker: the task's sessions, and the project's own sources
    /// when one of them works in the main checkout), or of the whole
    /// project without `session`.
    #[serde(rename = "logs.read")]
    Read {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
        #[serde(flatten)]
        query: LogQuery,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum LogsResponse {
    #[serde(rename = "logs.page")]
    Page(LogsPage),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let page = LogsPage {
            sources: vec![LogSource {
                id: "server:srv1".into(),
                kind: LogSourceKind::Server,
                label: "web".into(),
                session: Some(SessionId("s1".into())),
                ended: false,
            }],
            entries: vec![LogEntry {
                n: 7,
                source: "server:srv1".into(),
                at_ms: 1_000,
                level: LogLevel::Error,
                text: "TypeError: x is undefined".into(),
            }],
            next: 7,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Logs(LogsRequest::Read {
                    project: ProjectId("p1".into()),
                    session: Some(SessionId("s1".into())),
                    query: LogQuery {
                        source: Some("server:srv1".into()),
                        level: Some(LogLevel::Warning),
                        grep: Some("error".into()),
                        since: Some(6),
                        limit: Some(50),
                    },
                }),
                Request::Logs(LogsRequest::Read {
                    project: ProjectId("p1".into()),
                    session: None,
                    query: LogQuery::default(),
                }),
            ],
            "responses": [Response::Logs(LogsResponse::Page(page))],
        }));
    }
}
