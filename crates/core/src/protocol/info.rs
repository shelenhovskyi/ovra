//! `info.*`: who the core is.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::projects::{Project, ProjectId};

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
    /// Writes an export of everything (`docs/specs/export-import.md`) to
    /// the exports folder, with `ui`, the UI's own preferences by key.
    /// Answers `info.exported`.
    #[serde(rename = "info.export")]
    Export { ui: BTreeMap<String, String> },
    /// Shows the exports folder in the system file manager.
    #[serde(rename = "info.show_exports")]
    ShowExports,
    /// Keeps `data` (an export file in standard base64) to import.
    /// Answers `info.import_ready`.
    #[serde(rename = "info.receive_import")]
    ReceiveImport { data: String },
    /// Makes a backup, then adds what the kept export `name` holds and
    /// this Ovra lacks. Answers `info.imported`.
    #[serde(rename = "info.import")]
    Import { name: String },
    /// How Ovra's last run ended and whether this one is a safe start.
    /// Answers `info.crash`.
    #[serde(rename = "info.crash")]
    Crash,
    /// The person closed the crash line: it stays closed for this run.
    #[serde(rename = "info.dismiss_crash")]
    DismissCrash,
    /// An error the window's page did not catch, for this run's crash
    /// report. Nothing leaves the computer.
    #[serde(rename = "info.window_error")]
    WindowError { text: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum InfoResponse {
    #[serde(rename = "info")]
    Info(CoreInfo),
    #[serde(rename = "info.backups")]
    Backups(BackupState),
    /// The export's file name in the exports folder.
    #[serde(rename = "info.exported")]
    Exported { name: String },
    /// The name an export to import is kept under.
    #[serde(rename = "info.import_ready")]
    ImportReady { name: String },
    #[serde(rename = "info.imported")]
    Imported(Imported),
    #[serde(rename = "info.crash")]
    Crash(CrashState),
}

/// How Ovra's last run ended (`docs/guide/window.md`, "If Ovra quit unexpectedly").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashState {
    /// The last run's report, when it quit unexpectedly and left one, and
    /// the person has not closed its line in this run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub report: Option<CrashReport>,
    /// Ovra quit twice in a row while opening, so this run started without
    /// extensions and without bringing back editor tabs.
    #[serde(default)]
    pub safe_start: bool,
}

/// A crash report file's text, with secrets and the home folder taken out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashReport {
    /// When the run that wrote it started (milliseconds since the epoch).
    pub at_ms: u64,
    pub text: String,
}

/// What an import added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Imported {
    /// The projects that came in.
    pub added: Vec<Project>,
    /// Those of them whose folder is not on this computer.
    pub missing: Vec<ProjectId>,
    /// The UI's preferences from the export; the UI sets those it lacks.
    pub ui: BTreeMap<String, String>,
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
                Request::Info(InfoRequest::Export {
                    ui: BTreeMap::from([("ovra.look".into(), "{}".into())]),
                }),
                Request::Info(InfoRequest::ShowExports),
                Request::Info(InfoRequest::ReceiveImport { data: "AA==".into() }),
                Request::Info(InfoRequest::Import { name: "i1.ovra".into() }),
            ],
            "responses": [
                Response::Info(InfoResponse::Backups(state)),
                Response::Info(InfoResponse::Exported { name: "ovra-2026-12-10.ovra".into() }),
                Response::Info(InfoResponse::ImportReady { name: "i1.ovra".into() }),
                Response::Info(InfoResponse::Imported(Imported {
                    added: vec![Project {
                        id: ProjectId("p1".into()),
                        name: "app".into(),
                        parent: None,
                        root: "/work/app".into(),
                        last_opened_ms: None,
                        trusted: false,
                    }],
                    missing: vec![ProjectId("p1".into())],
                    ui: BTreeMap::new(),
                })),
            ],
            "events": [Event::from(InfoEvent::Backups(state))],
        }));
    }

    #[test]
    fn crash_wire_format_is_stable() {
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Info(InfoRequest::Crash),
                Request::Info(InfoRequest::DismissCrash),
                Request::Info(InfoRequest::WindowError { text: "TypeError: x is null".into() }),
            ],
            "responses": [
                Response::Info(InfoResponse::Crash(CrashState {
                    report: Some(CrashReport { at_ms: 1_000, text: "panicked".into() }),
                    safe_start: true,
                })),
                Response::Info(InfoResponse::Crash(CrashState::default())),
            ],
        }));
    }
}
