//! Files and folders outside every project that a link the person pressed
//! names (`fs.read_outside`, `open.*_outside`). Only the window asks: the
//! phone cannot (`companion.rs`), and no agent tool reaches these. The
//! person reads as themselves, so any place on the computer opens, except
//! keys and logins, the system's live files and Ovra's own data, judged
//! where the link leads.

use std::path::{Component, Path, PathBuf};

use super::Core;
use crate::path::RelPath;
use crate::protected::KEYS_IN_HOME;
use crate::protocol::{ErrorCode, ProtocolError};

/// Logins and passwords [`KEYS_IN_HOME`] leaves to the sandboxes' own
/// rules but a click must not show: other browsers' profiles, other
/// agents' and tools' logins, mail. Matched as a run of folder names.
const KEYS_TO_SHOW: [&str; 17] = [
    ".claude.json",
    ".config/github-copilot",
    ".config/bravesoftware",
    ".config/microsoft-edge",
    ".config/vivaldi",
    ".config/opera",
    ".thunderbird",
    "Library/Thunderbird",
    "Library/Application Support/BraveSoftware",
    "Library/Application Support/Microsoft Edge",
    "Library/Application Support/Arc",
    "Library/Application Support/Vivaldi",
    "Library/Application Support/com.operasoftware.Opera",
    "AppData/Local/Google",
    "AppData/Local/Microsoft/Edge",
    "AppData/Local/BraveSoftware",
    "AppData/Roaming/Mozilla",
];

/// The system's live files: devices, processes (their environments hold
/// keys) and the kernel's settings.
const SYSTEM: [&str; 3] = ["dev", "proc", "sys"];

impl Core {
    /// The place `raw` names, as the folder it is in, its name there and
    /// whether it is a folder itself. `raw` is absolute or starts with `~/`
    /// (the home folder), written plainly: no `.`, `..` or empty part, but
    /// one `/` may end a folder. The services resolve the name again under
    /// that folder and refuse it when a link leads it out; [`Core::still_shown`]
    /// checks again after a read.
    pub(crate) async fn outside(
        &self,
        raw: &str,
    ) -> Result<(PathBuf, RelPath, bool), ProtocolError> {
        let given = raw.strip_suffix('/').unwrap_or(raw);
        let parts = given
            .strip_prefix("~/")
            .or_else(|| given.strip_prefix('/'))
            .filter(|rest| !rest.contains(['\\', '\0']))
            .filter(|rest| rest.split('/').all(|seg| !matches!(seg, "" | "." | "..")))
            .ok_or_else(|| {
                ProtocolError::new(ErrorCode::BadRequest, "name a file by its full path")
            })?;
        self.refuse(Path::new(parts), raw).await?;
        let real = self.inner.fs.real_path(given.to_owned()).await?;
        self.refuse(&real.path, raw).await?;
        if !real.folder && !real.file {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!("{raw} is not a plain file"),
            ));
        }
        let (Some(folder), Some(name)) = (real.path.parent(), real.path.file_name()) else {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "name a file or folder",
            ));
        };
        let name = RelPath::parse(&name.to_string_lossy())?;
        Ok((folder.to_path_buf(), name, real.folder))
    }

    /// After a read: refuses when `raw` now leads somewhere it may not,
    /// as when the file was swapped for a link while it was read.
    pub(crate) async fn still_shown(&self, raw: &str) -> Result<(), ProtocolError> {
        let given = raw.strip_suffix('/').unwrap_or(raw);
        let real = self.inner.fs.real_path(given.to_owned()).await?;
        self.refuse(&real.path, raw).await
    }

    /// Refuses a path that holds keys, passwords or logins, anywhere on the
    /// computer, the system's live files, or Ovra's own data.
    async fn refuse(&self, path: &Path, raw: &str) -> Result<(), ProtocolError> {
        let held = names(path);
        let system =
            path.is_absolute() && held.first().is_some_and(|n| SYSTEM.contains(&n.as_str()));
        let keys = KEYS_IN_HOME.iter().chain(&KEYS_TO_SHOW).any(|entry| {
            let parts = names(Path::new(entry));
            held.windows(parts.len()).any(|w| w == parts.as_slice())
        });
        if system || keys || crate::context::names_key(&held.join("/")) {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!("{raw} holds keys or passwords"),
            ));
        }
        if let Some(data) = self.data_dir() {
            // Also where the data folder itself leads.
            let real = self.inner.fs.real_path(data.display().to_string()).await;
            let within = |data: &Path| held.starts_with(&names(data));
            if within(data) || real.is_ok_and(|real| within(&real.path)) {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    format!("{raw} is Ovra's own data"),
                ));
            }
        }
        Ok(())
    }
}

/// `path`'s folder and file names in lower case: compared whole, so
/// separators and letter case do not matter.
fn names(path: &Path) -> Vec<String> {
    path.components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}
