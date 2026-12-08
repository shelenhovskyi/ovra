//! `open.*`: hand things over to other applications.

use serde::{Deserialize, Serialize};

use super::projects::ProjectId;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum OpenRequest {
    /// Opens a project file in the user's external editor.
    #[serde(rename = "open.external")]
    External {
        project: ProjectId,
        path: String,
        line: Option<u32>,
    },
    /// Opens a web page in the system browser. Only `http` and `https` URLs
    /// are accepted.
    #[serde(rename = "open.url")]
    Url { url: String },
    /// Shows a project file or directory in the system file manager
    /// (Finder, Explorer, ...); `""` shows the project folder.
    #[serde(rename = "open.reveal")]
    Reveal { project: ProjectId, path: String },
    /// Opens a project file in the system's default app for its type, never
    /// in `$VISUAL` or `$EDITOR`. A file that app would run as a program is
    /// refused.
    #[serde(rename = "open.default")]
    Default { project: ProjectId, path: String },
    /// Opens a project file in the app the person picked (`app`, an absolute
    /// path to a macOS `.app` bundle). macOS only; a file that could run as a
    /// program is refused.
    /// Shows a file outside every project, by its absolute path, in the
    /// system file manager; only where `fs.read_outside` reads one.
    #[serde(rename = "open.reveal_outside")]
    RevealOutside { path: String },
    /// Opens a file outside every project in the system's default app, as
    /// `open.default` does; only where `fs.read_outside` reads one.
    #[serde(rename = "open.default_outside")]
    DefaultOutside { path: String },
    #[serde(rename = "open.with")]
    With {
        project: ProjectId,
        path: String,
        app: String,
    },
}
