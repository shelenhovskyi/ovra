//! `ext.*`: the extensions the person added (ADR 0031,
//! `docs/specs/extensions.md`). Nothing of an extension runs through these.

use serde::{Deserialize, Serialize};

use super::projects::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum ExtRequest {
    /// Every extension in Ovra's extensions folder; `off_here` is for
    /// `project`.
    #[serde(rename = "ext.list")]
    List {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },
    /// Reads the folder the person picked (an absolute path) without
    /// copying it: what it would bring.
    #[serde(rename = "ext.inspect")]
    Inspect { folder: String },
    /// Copies the folder in. `hash` is the one `ext.inspect` showed; a
    /// folder that changed since is refused (`conflict`). `unsandboxed`
    /// is "Run without the sandbox" as the person set it where they
    /// pressed Add; an update that brings nothing more keeps the earlier
    /// choice.
    #[serde(rename = "ext.add")]
    Add {
        folder: String,
        hash: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        unsandboxed: bool,
    },
    /// Turns the extension off and moves it aside until Ovra starts again.
    #[serde(rename = "ext.remove")]
    Remove { id: String },
    #[serde(rename = "ext.undo_remove")]
    UndoRemove { id: String },
    /// The switch on the extension's row; only for a `ready` one.
    #[serde(rename = "ext.set")]
    Set { id: String, on: bool },
    /// "Off in this project", inverted: `on` is whether it is on in `project`.
    #[serde(rename = "ext.set_here")]
    SetHere {
        id: String,
        project: ProjectId,
        on: bool,
    },
    /// "Run without the sandbox": whether the extension's programs may
    /// run where there is no sandbox; only for a `ready` one.
    #[serde(rename = "ext.set_unsandboxed")]
    SetUnsandboxed { id: String, on: bool },
    /// Formats `text`, the shown text of the file at `path`, with the
    /// first formatter installed for it (level 2): the formatted text, or
    /// `None` when no formatter is known for it; `not_found` names one
    /// known but not installed and its install line. Only for a trusted
    /// project (`forbidden` otherwise); `unavailable` for an extension's
    /// formatter without the sandbox and without "Run without the sandbox".
    #[serde(rename = "ext.format")]
    Format {
        project: ProjectId,
        path: String,
        text: String,
    },
    /// Checks `text`, the shown text of the file at `path`, with every
    /// linter installed for it: what they report for that file. None for
    /// an untrusted project; without the sandbox, only Ovra's own and
    /// those of extensions set to run without it.
    #[serde(rename = "ext.lint")]
    Lint {
        project: ProjectId,
        path: String,
        text: String,
    },
    /// The screens (level 4) that extensions on in `project` offer for the
    /// file at `path`, in the order they were added; none where screens
    /// are not offered (`ExtRow::screens_off`) or for a file no screen may
    /// open.
    #[serde(rename = "ext.viewers")]
    Viewers { project: ProjectId, path: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ExtResponse {
    #[serde(rename = "ext.list")]
    List(Vec<ExtRow>),
    #[serde(rename = "ext.inspected")]
    Inspected(Inspected),
    #[serde(rename = "ext.formatted")]
    Formatted(Option<String>),
    #[serde(rename = "ext.linted")]
    Linted(Vec<ExtDiagnostic>),
    #[serde(rename = "ext.viewers")]
    Viewers(Vec<ExtViewer>),
}

/// A screen an extension offers for a file: the app opens it by `ext` and
/// `title` names it in the file's "Table | Text" switch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtViewer {
    pub ext: String,
    pub title: String,
}

/// Why an extension's screens open nowhere in this Ovra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreensOff {
    /// Headless mode in a browser: screens work only in the app.
    App,
    /// The app, on a system whose webview has not passed Ovra's checks.
    NotHere,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum ExtEvent {
    /// An extension was added, removed, put back or switched.
    #[serde(rename = "ext.changed")]
    Changed,
}

/// One extension in Ovra's extensions folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtRow {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The extension's own words, shown apart from `sentences`.
    pub description: String,
    /// What it brings, in Ovra's words built from its manifest.
    pub sentences: Vec<String>,
    /// Whether its switch is on; never for one that is not `ready`.
    pub on: bool,
    /// Whether it is off in the project `ext.list` asked for.
    pub off_here: bool,
    pub state: ExtState,
    /// Whether it brings programs (language servers, formatters,
    /// linters, a background run) and there is no sandbox now: they run
    /// only with `unsandboxed`.
    pub needs_sandbox: bool,
    /// "Run without the sandbox", as the person set it.
    pub unsandboxed: bool,
    /// Why its screens open nowhere here; only for one that brings screens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screens_off: Option<ScreensOff>,
    /// Why the folder cannot be read, for `unreadable`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtState {
    /// Its files are the ones the person added.
    Ready,
    /// Its files changed since, or Ovra never added it: it stays off
    /// until the person adds it again.
    Changed,
    /// Its folder cannot be read; `problem` says why.
    Unreadable,
}

/// One finding of a linter in the file it checked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtDiagnostic {
    /// From 1.
    pub line: u32,
    /// From 1, in characters; `None` for the whole line.
    pub column: Option<u32>,
    pub end_line: Option<u32>,
    pub end_column: Option<u32>,
    pub severity: ExtSeverity,
    pub message: String,
    /// The linter's name.
    pub source: String,
    /// The rule, when the linter names one.
    pub code: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExtSeverity {
    Error,
    Warning,
    Info,
}

/// A folder the person picked, as `ext.add` would take it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Inspected {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub sentences: Vec<String>,
    /// Pass back to `ext.add`.
    pub hash: String,
    /// The version it replaces, when one with its id was added before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replaces: Option<String>,
    /// Whether the person must read the sentences and press Add: a new
    /// extension, or an update that brings more than they accepted. When
    /// false, the front end adds it at once.
    pub asks: bool,
    /// As [`ExtRow::needs_sandbox`]: the Add sheet offers "Run without
    /// the sandbox".
    pub needs_sandbox: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let row = ExtRow {
            id: "acme.csv-table".into(),
            name: "CSV table".into(),
            version: "1.2.0".into(),
            description: "Shows .csv files as a table.".into(),
            sentences: vec!["Shows .csv files you open as \"Table\".".into()],
            on: true,
            off_here: false,
            state: ExtState::Ready,
            needs_sandbox: true,
            unsandboxed: true,
            screens_off: Some(ScreensOff::App),
            problem: None,
        };
        let broken = ExtRow {
            id: "acme.gone".into(),
            name: "acme.gone".into(),
            version: String::new(),
            description: String::new(),
            sentences: Vec::new(),
            on: false,
            off_here: true,
            state: ExtState::Unreadable,
            needs_sandbox: false,
            unsandboxed: false,
            screens_off: None,
            problem: Some("view/x is a link".into()),
        };
        let p1 = ProjectId("p1".into());
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Ext(ExtRequest::List { project: Some(p1.clone()) }),
                Request::Ext(ExtRequest::List { project: None }),
                Request::Ext(ExtRequest::Inspect { folder: "/home/a/csv".into() }),
                Request::Ext(ExtRequest::Add { folder: "/home/a/csv".into(), hash: "ab12".into(), unsandboxed: false }),
                Request::Ext(ExtRequest::Add { folder: "/home/a/csv".into(), hash: "ab12".into(), unsandboxed: true }),
                Request::Ext(ExtRequest::Remove { id: "acme.csv-table".into() }),
                Request::Ext(ExtRequest::UndoRemove { id: "acme.csv-table".into() }),
                Request::Ext(ExtRequest::Set { id: "acme.csv-table".into(), on: false }),
                Request::Ext(ExtRequest::SetHere { id: "acme.csv-table".into(), project: p1.clone(), on: false }),
                Request::Ext(ExtRequest::SetUnsandboxed { id: "acme.csv-table".into(), on: true }),
                Request::Ext(ExtRequest::Format { project: p1.clone(), path: "src/a.py".into(), text: "x=1\n".into() }),
                Request::Ext(ExtRequest::Lint { project: p1.clone(), path: "src/a.py".into(), text: "import os\n".into() }),
                Request::Ext(ExtRequest::Viewers { project: p1, path: "data/a.csv".into() }),
            ],
            "responses": [
                Response::Ext(ExtResponse::List(vec![row, broken])),
                Response::Ext(ExtResponse::Inspected(Inspected {
                    id: "acme.csv-table".into(),
                    name: "CSV table".into(),
                    version: "1.3.0".into(),
                    description: "Shows .csv files as a table.".into(),
                    sentences: vec!["Shows .csv files you open as \"Table\".".into()],
                    hash: "ab12".into(),
                    replaces: Some("1.2.0".into()),
                    asks: false,
                    needs_sandbox: true,
                })),
                Response::Ext(ExtResponse::Formatted(Some("x = 1\n".into()))),
                Response::Ext(ExtResponse::Formatted(None)),
                Response::Ext(ExtResponse::Linted(vec![ExtDiagnostic {
                    line: 1,
                    column: Some(8),
                    end_line: Some(1),
                    end_column: Some(10),
                    severity: ExtSeverity::Warning,
                    message: "`os` imported but unused".into(),
                    source: "Ruff".into(),
                    code: Some("F401".into()),
                }])),
                Response::Ext(ExtResponse::Viewers(vec![ExtViewer {
                    ext: "acme.csv-table".into(),
                    title: "Table".into(),
                }])),
            ],
            "events": [Event::from(ExtEvent::Changed)],
        }));
    }
}
