//! `info.*`: who the core is.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum InfoRequest {
    #[serde(rename = "info.get")]
    Get,
    /// When Ovra last copied its database (Settings > About).
    #[serde(rename = "info.backups")]
    Backups,
    /// Shows the backups folder in the system file manager.
    #[serde(rename = "info.show_backups")]
    ShowBackups,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum InfoResponse {
    #[serde(rename = "info")]
    Info(CoreInfo),
    #[serde(rename = "info.backups")]
    Backups(BackupState),
}

/// Ovra's daily copies of its database.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupState {
    /// Whether this Ovra makes them (not without a database).
    pub on: bool,
    /// When the newest was made (milliseconds since the epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_ms: Option<u64>,
}

/// Static facts about the running core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreInfo {
    pub name: String,
    pub version: String,
    /// How the front end is connected, e.g. `tauri` or `headless`.
    pub mode: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum InfoEvent {
    /// The core is up and accepting requests.
    #[serde(rename = "info.ready")]
    Ready,
    /// The client fell behind and missed `skipped` events. Its view of the
    /// core may be stale: it should reload whatever it shows.
    #[serde(rename = "info.resync")]
    Resync { skipped: u64 },
    /// A new copy of the database was made.
    #[serde(rename = "info.backups")]
    Backups(BackupState),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn backups_wire_format_is_stable() {
        let state = BackupState {
            on: true,
            last_ms: Some(1_000),
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Info(InfoRequest::Backups),
                Request::Info(InfoRequest::ShowBackups),
            ],
            "responses": [Response::Info(InfoResponse::Backups(state))],
            "events": [Event::from(InfoEvent::Backups(state))],
        }));
    }
}
