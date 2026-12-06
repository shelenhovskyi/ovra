//! The screens open now (level 4, `docs/specs/extensions.md`): the app
//! makes each screen's webview (`ext-screen-<n>`); the core decides which
//! screen may open for a file, ties screen `n` to that one file and its
//! extension, hands it its file once, and answers its served path. No
//! bridge call names a path: everything is looked up by `n`.

use std::collections::BTreeMap;
use std::sync::PoisonError;

use serde_json::{Value, json};

use super::screen::{MAX_MESSAGE, Served, route, theme_ok};
use super::tools::files_match;
use super::{Manifest, Viewer, handle, viewer_may_open};
use crate::Core;
use crate::path::RelPath;
use crate::protocol::ext::{ExtEvent, ExtViewer, ScreensOff};
use crate::protocol::fs::{EntryKind, FileBody};
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};

/// Whether this Ovra offers screens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ScreensHere {
    /// Headless mode: a browser cannot give a screen a process of its own.
    #[default]
    Browser,
    /// The app is checking its webview at start.
    Checking,
    /// The app, on a system whose webview did not pass (or was not
    /// checked yet).
    Off,
    On,
}

impl ScreensHere {
    /// What an extension's page says, for one that brings screens.
    pub(crate) fn off(self) -> Option<ScreensOff> {
        match self {
            Self::Browser => Some(ScreensOff::App),
            Self::Off => Some(ScreensOff::NotHere),
            Self::Checking | Self::On => None,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Screens {
    here: ScreensHere,
    last: u64,
    open: BTreeMap<u64, Screen>,
}

#[derive(Debug)]
struct Screen {
    project: ProjectId,
    path: String,
    ext: String,
    /// The extension's hash and the viewer's entry it opened with.
    hash: String,
    entry: String,
    writes: bool,
    /// What `ext_ready` answers, until it was asked once.
    ready: Option<Value>,
}

/// A screen the app may now make: webview `ext-screen-<n>` loading
/// `entry` of `ext`'s served path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedScreen {
    pub n: u64,
    pub ext: String,
    pub entry: String,
}

/// The file screen `n` was opened for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenFile {
    pub project: ProjectId,
    pub path: String,
}

impl Core {
    fn screens(&self) -> std::sync::MutexGuard<'_, Screens> {
        self.ext()
            .screens
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn screens_here(&self) -> ScreensHere {
        self.screens().here
    }

    /// Sets whether screens are offered here; the app calls it after its
    /// checks at start. Pages and open files are told.
    pub fn set_screens(&self, here: ScreensHere) {
        let changed = std::mem::replace(&mut self.screens().here, here) != here;
        if changed {
            self.emit(ExtEvent::Changed);
        }
    }

    /// Ties a new screen of extension `ext` to the file at `path`, holding
    /// `unsaved` (the editor's text, when it differs from the file) or the
    /// file's text, and the main window's `theme`.
    pub async fn open_screen(
        &self,
        project: &ProjectId,
        path: &str,
        ext: &str,
        unsaved: Option<String>,
        theme: BTreeMap<String, String>,
    ) -> Result<OpenedScreen, ProtocolError> {
        if !theme_ok(&theme) {
            return Err(ProtocolError::new(ErrorCode::BadRequest, "not a theme"));
        }
        let Some((hash, manifest, viewer)) = offered(self, project, path)
            .await?
            .into_iter()
            .find(|(_, m, _)| m.id == ext)
        else {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "no screen of that extension opens this file",
            ));
        };
        let text = match unsaved {
            Some(text) => text,
            None => {
                let rel = RelPath::parse(path)?;
                match self
                    .fs_service()
                    .read_file(self.root(project)?, rel)
                    .await?
                    .body
                {
                    FileBody::Text { text } => text,
                    _ => {
                        return Err(ProtocolError::new(
                            ErrorCode::BadRequest,
                            "the file is not text",
                        ));
                    }
                }
            }
        };
        if text.len() > MAX_MESSAGE {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "the file is too large",
            ));
        }
        let settings: serde_json::Map<String, Value> = manifest
            .settings
            .iter()
            .filter_map(|s| Some((s.key.clone(), s.default.clone()?)))
            .collect();
        let ready = json!({
            "file": { "path": path, "text": text },
            "theme": theme,
            "settings": settings,
        });
        let mut screens = self.screens();
        screens.last += 1;
        let n = screens.last;
        screens.open.insert(
            n,
            Screen {
                project: project.clone(),
                path: path.to_owned(),
                ext: ext.to_owned(),
                hash,
                entry: viewer.entry.clone(),
                writes: viewer.writes,
                ready: Some(ready),
            },
        );
        Ok(OpenedScreen {
            n,
            ext: ext.to_owned(),
            entry: viewer.entry,
        })
    }

    /// `ext_ready`: screen `n`'s file, theme and settings, once.
    pub fn screen_ready(&self, n: u64) -> Result<Value, ProtocolError> {
        self.screens()
            .open
            .get_mut(&n)
            .ok_or_else(no_screen)?
            .ready
            .take()
            .ok_or_else(|| ProtocolError::new(ErrorCode::Conflict, "the file was handed over"))
    }

    /// The file screen `n` changes through `ext_changed`; refused for a
    /// viewer that does not write.
    pub fn screen_writes(&self, n: u64) -> Result<ScreenFile, ProtocolError> {
        let screens = self.screens();
        let screen = screens.open.get(&n).ok_or_else(no_screen)?;
        if !screen.writes {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                "this screen does not change files",
            ));
        }
        Ok(ScreenFile {
            project: screen.project.clone(),
            path: screen.path.clone(),
        })
    }

    /// Whether screen `n` is open.
    pub fn screen_open(&self, n: u64) -> bool {
        self.screens().open.contains_key(&n)
    }

    /// Forgets screen `n`; its served path answers nothing from now on.
    pub fn close_screen(&self, n: u64) {
        self.screens().open.remove(&n);
    }

    /// The open screens that may no longer be open: screens went off;
    /// their extension is off, removed or changed since the screen opened;
    /// or it no longer offers that screen, as it opened, for the file. The
    /// app closes them.
    pub async fn screens_gone(&self) -> Vec<u64> {
        type Opened = (u64, ProjectId, String, (String, String, String, bool));
        let open: Vec<Opened> = self
            .screens()
            .open
            .iter()
            .map(|(n, s)| {
                let seen = (s.ext.clone(), s.hash.clone(), s.entry.clone(), s.writes);
                (*n, s.project.clone(), s.path.clone(), seen)
            })
            .collect();
        let mut gone = Vec::new();
        for (n, project, path, seen) in open {
            let offers = offered(self, &project, &path).await.unwrap_or_default();
            let still = offers
                .into_iter()
                .any(|(hash, m, v)| (m.id, hash, v.entry, v.writes) == seen);
            if !still {
                gone.push(n);
            }
        }
        gone
    }

    /// What screen `n`'s served path answers to a request for `uri`
    /// (`get`: the request is a GET); `None` for any other webview. Reads
    /// a file of the extension's folder: call it off the async threads.
    pub fn serve_screen(&self, n: Option<u64>, get: bool, uri: &str) -> Served {
        let Some(ext) = n.and_then(|n| self.screens().open.get(&n).map(|s| s.ext.clone())) else {
            return Served::refused(403, None);
        };
        if !get {
            return Served::refused(405, Some(&ext));
        }
        let (file, mime) = match route(uri, &ext) {
            Ok(found) => found,
            Err(status) => return Served::refused(status, Some(&ext)),
        };
        match self.ext().service().read_file(&ext, &file) {
            Ok(bytes) => Served::file(&ext, mime, bytes),
            Err(_) => Served::refused(404, Some(&ext)),
        }
    }
}

fn no_screen() -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, "no such screen")
}

/// The extensions whose screens may open in `project`, read off the
/// async threads: it hashes their files. Any project, trusted or not: a
/// screen sees only the one file it opened.
async fn screens_on(core: &Core, project: &ProjectId) -> Vec<(String, Manifest)> {
    let (core, project) = (core.clone(), project.clone());
    tokio::task::spawn_blocking(move || handle::on_here(&core, &project))
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|ext| (ext.hash, ext.manifest))
        .collect()
}

/// `ext.viewers`: the screens offered for the file at `path`.
pub(crate) async fn viewers(
    core: &Core,
    project: &ProjectId,
    path: &str,
) -> Result<Vec<ExtViewer>, ProtocolError> {
    Ok(offered(core, project, path)
        .await?
        .into_iter()
        .map(|(_, m, v)| ExtViewer {
            ext: m.id,
            title: v.title,
        })
        .collect())
}

/// Each extension's first screen for the file at `path`, with the
/// extension's hash, when screens are on here and a screen may open that
/// file: a name a viewer may claim, and a plain file with no link on the
/// way to it.
async fn offered(
    core: &Core,
    project: &ProjectId,
    path: &str,
) -> Result<Vec<(String, Manifest, Viewer)>, ProtocolError> {
    let rel = RelPath::parse(path)?;
    let root = core.root(project)?;
    if core.screens_here() != ScreensHere::On || !viewer_may_open(path) {
        return Ok(Vec::new());
    }
    let mut parent = RelPath::parse("")?;
    let parts: Vec<&str> = rel.as_str().split('/').collect();
    for (i, part) in parts.iter().enumerate() {
        let listing = core
            .fs_service()
            .list_dir(root.clone(), parent.clone())
            .await?;
        let last = i + 1 == parts.len();
        let plain = listing.entries.iter().any(|e| {
            e.name == *part
                && e.kind
                    == if last {
                        EntryKind::File
                    } else {
                        EntryKind::Dir
                    }
        });
        if !plain {
            return Ok(Vec::new());
        }
        parent = RelPath::parse(&parts[..=i].join("/"))?;
    }
    let name = parts.last().copied().unwrap_or_default();
    Ok(screens_on(core, project)
        .await
        .into_iter()
        .filter_map(|(hash, mut m)| {
            let at = m.viewers.iter().position(|v| files_match(&v.files, name))?;
            let viewer = m.viewers.swap_remove(at);
            Some((hash, m, viewer))
        })
        .collect())
}

#[cfg(test)]
#[path = "screens/tests.rs"]
mod tests;
