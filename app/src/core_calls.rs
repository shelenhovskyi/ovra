//! What the window asks its core besides the page's frames (ADR 0040,
//! `docs/specs/background-core.md`, "App lines"): the Quit question, drops
//! and imports, project folders for dragging files out, and extension
//! screens. The window writes a [`Call`] as `{"app": {"id", "call"}}`; the
//! core answers through [`Calls`]. Only the window writes these lines, never
//! its page. Security code.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use ovra_core::Core;
use ovra_core::ext::ScreensHere;
use ovra_core::ext::screen::Served;
use ovra_core::path::RelPath;
use ovra_core::protocol::projects::ProjectId;
use ovra_core::services::ProjectStore as _;
use ovra_fs_index::{Clash, Drops, FsIndex, Imported};
use ovra_store::Store;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One thing the window asks its core.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Call {
    /// Why quitting now would stop work, if it would.
    QuitWarning {},
    /// Keeps files dropped on the window; answers their id.
    Drop {
        paths: Vec<PathBuf>,
    },
    /// `ovra_import_drop`: copies drop `drop_id` into a project.
    ImportDrop {
        drop_id: String,
        project: ProjectId,
        target_dir: String,
        clash: ClashAnswer,
    },
    /// The folder of `project`, for dragging its files out.
    ProjectRoot {
        project: ProjectId,
    },
    /// Whether this window offers extension screens.
    SetScreens {
        here: Here,
    },
    OpenScreen {
        project: ProjectId,
        path: String,
        ext: String,
        text: Option<String>,
        theme: BTreeMap<String, String>,
    },
    ScreenReady {
        n: u64,
    },
    ScreenWrites {
        n: u64,
    },
    ScreenOpen {
        n: u64,
    },
    CloseScreen {
        n: u64,
    },
    ScreensGone {},
    /// What screen `n` (`None`: not a screen) gets for `uri`.
    ServeScreen {
        n: Option<u64>,
        get: bool,
        uri: String,
    },
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ClashAnswer {
    Ask,
    Replace,
    KeepBoth,
}

/// [`ScreensHere`] as the window may set it.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Here {
    Checking,
    Off,
    On,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum ImportReply {
    Clashes {
        names: Vec<String>,
    },
    Copied {
        paths: Vec<String>,
        skipped_links: Vec<String>,
    },
}

/// A screen the window may now make (`ovra_core::ext::OpenedScreen`).
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Opened {
    pub(crate) n: u64,
    pub(crate) ext: String,
    pub(crate) entry: String,
}

/// An answer for a screen's request ([`Served`]), its body in base64.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Answer {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    #[serde(with = "body")]
    pub(crate) body: Vec<u8>,
}

impl From<Served> for Answer {
    fn from(served: Served) -> Self {
        Self {
            status: served.status,
            headers: served
                .headers
                .into_iter()
                .map(|(name, value)| (name.to_owned(), value))
                .collect(),
            body: served.body,
        }
    }
}

mod body {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;
    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(body: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&STANDARD.encode(body))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        let text = String::deserialize(d)?;
        STANDARD.decode(text).map_err(serde::de::Error::custom)
    }
}

/// The core's side: answers [`Call`]s with the core and what its process
/// keeps beside it.
#[derive(Clone)]
pub(crate) struct Calls {
    core: Core,
    fs: Arc<FsIndex>,
    projects: Arc<Store>,
    /// Files dropped on the window, kept here so no client names a path.
    drops: Arc<Drops>,
}

impl Calls {
    pub(crate) fn new(core: Core, fs: Arc<FsIndex>, projects: Arc<Store>) -> Self {
        Self {
            core,
            fs,
            projects,
            drops: Arc::new(Drops::new()),
        }
    }

    /// Answers `call`, read from an app line.
    pub(crate) async fn answer(&self, call: Value) -> Result<Value, String> {
        let call: Call = serde_json::from_value(call).map_err(|e| format!("not a call: {e}"))?;
        let answer = match call {
            Call::QuitWarning {} => to_value(self.core.quit_warning())?,
            Call::Drop { paths } => to_value(self.drops.put(paths, Instant::now()))?,
            Call::ImportDrop {
                drop_id,
                project,
                target_dir,
                clash,
            } => to_value(self.import(drop_id, project, &target_dir, clash).await?)?,
            Call::ProjectRoot { project } => {
                to_value(self.projects.get(&project).map_err(|e| e.message)?.root)?
            }
            Call::SetScreens { here } => {
                self.core.set_screens(match here {
                    Here::Checking => ScreensHere::Checking,
                    Here::Off => ScreensHere::Off,
                    Here::On => ScreensHere::On,
                });
                Value::Null
            }
            Call::OpenScreen {
                project,
                path,
                ext,
                text,
                theme,
            } => {
                let opened = self
                    .core
                    .open_screen(&project, &path, &ext, text, theme)
                    .await
                    .map_err(|e| e.message)?;
                to_value(Opened {
                    n: opened.n,
                    ext: opened.ext,
                    entry: opened.entry,
                })?
            }
            Call::ScreenReady { n } => self.core.screen_ready(n).map_err(|e| e.message)?,
            Call::ScreenWrites { n } => {
                self.core.screen_writes(n).map_err(|e| e.message)?;
                Value::Null
            }
            Call::ScreenOpen { n } => Value::Bool(self.core.screen_open(n)),
            Call::CloseScreen { n } => {
                self.core.close_screen(n);
                Value::Null
            }
            Call::ScreensGone {} => to_value(self.core.screens_gone().await)?,
            Call::ServeScreen { n, get, uri } => {
                // Reads a file of the extension's folder.
                let core = self.core.clone();
                let served = tokio::task::spawn_blocking(move || core.serve_screen(n, get, &uri))
                    .await
                    .map_err(|e| format!("serving failed: {e}"))?;
                to_value(Answer::from(served))?
            }
        };
        Ok(answer)
    }

    /// Copies drop `drop_id` into the folder `target_dir` of `project`
    /// (`FsIndex::import_drop`). With `clash: "ask"` and a name that exists
    /// already, nothing is copied, the names come back and the drop stays
    /// for the person's answer until it expires; any other outcome uses it
    /// up.
    async fn import(
        &self,
        drop_id: String,
        project: ProjectId,
        target_dir: &str,
        clash: ClashAnswer,
    ) -> Result<ImportReply, String> {
        let into = RelPath::parse(target_dir).map_err(|e| e.message)?;
        // A drop for a message box goes to the project's attachments in
        // Ovra's data folder (`context.attachments` names that folder).
        let attachments = into.as_str() == ".ovra-attachments";
        let (root, into) = if attachments {
            let folder = self
                .core
                .attachments_folder(&project)
                .map_err(|e| e.message)?;
            (folder, RelPath::root())
        } else {
            let root = self.projects.get(&project).map_err(|e| e.message)?.root;
            (PathBuf::from(root), into)
        };
        let clash = match clash {
            ClashAnswer::Ask => Clash::Ask,
            ClashAnswer::Replace => Clash::Replace,
            ClashAnswer::KeepBoth => Clash::KeepBoth,
        };
        let (fs, drops) = (Arc::clone(&self.fs), Arc::clone(&self.drops));
        let done = tokio::task::spawn_blocking(move || {
            fs.import_drop(&drops, &drop_id, Instant::now(), &root, &into, clash)
        })
        .await
        .map_err(|err| format!("Copying failed: {err}"))?;
        Ok(match done.map_err(|e| e.message)? {
            Imported::Clashes(names) => ImportReply::Clashes { names },
            Imported::Copied {
                paths,
                skipped_links,
            } => {
                if attachments {
                    return Ok(ImportReply::Copied {
                        paths: paths.iter().map(Core::attachment_chip).collect(),
                        skipped_links,
                    });
                }
                // Replaced entries are among `paths`: they keep their names.
                self.core.person_changed(&project, &paths);
                ImportReply::Copied {
                    paths: paths.iter().map(|p| p.as_str().to_owned()).collect(),
                    skipped_links,
                }
            }
        })
    }
}

impl ovra_transport::stdio::AppLines for Calls {
    fn call(&self, call: Value) -> ovra_transport::stdio::AppAnswer {
        let calls = self.clone();
        Box::pin(async move { calls.answer(call).await })
    }
}

fn to_value(value: impl Serialize) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|e| format!("no answer: {e}"))
}

#[cfg(test)]
#[path = "core_calls/tests.rs"]
mod tests;
