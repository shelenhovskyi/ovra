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
/// agents' and tools' logins, mail, Windows' saved passwords. Matched as
/// a run of folder names. Arc on Windows (`Packages/TheBrowserCompany.Arc_…`)
/// is not matched: its folder name carries a hash.
const KEYS_TO_SHOW: [&str; 28] = [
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
    "AppData/Roaming/Opera Software",
    "AppData/Local/Vivaldi",
    "AppData/Roaming/Thunderbird",
    "AppData/Local/github-copilot",
    "AppData/Roaming/Microsoft/Credentials",
    "AppData/Local/Microsoft/Credentials",
    "AppData/Roaming/Microsoft/Protect",
    // Flatpak apps keep their settings in `config` (no dot).
    "config/google-chrome",
    "config/chromium",
    "config/bravesoftware",
    "config/microsoft-edge",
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
        if let Some((folder, name)) = self.attachment(raw)? {
            return Ok((folder, name, false));
        }
        let given = raw.strip_suffix('/').unwrap_or(raw);
        let parts = given
            .strip_prefix("~/")
            .or_else(|| given.strip_prefix('/'))
            .filter(|rest| !rest.contains(['\\', '\0']))
            .filter(|rest| rest.split('/').all(|seg| !matches!(seg, "" | "." | "..")))
            .ok_or_else(|| {
                ProtocolError::new(ErrorCode::BadRequest, "name a file by its full path")
            })?;
        let data = self.real_data().await;
        refuse(Path::new(parts), &data, raw)?;
        let real = self.inner.fs.real_path(given.to_owned()).await?;
        refuse(&real.path, &data, raw)?;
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
        if self.attachment(raw)?.is_some() {
            return Ok(());
        }
        let given = raw.strip_suffix('/').unwrap_or(raw);
        let real = self.inner.fs.real_path(given.to_owned()).await?;
        refuse(&real.path, &self.real_data().await, raw)
    }

    /// A file in a project's attachments (`docs/specs/attachments.md`),
    /// which live in Ovra's data folder but are the person's own: the
    /// folder and the file's path there. The service refuses a link in it.
    fn attachment(&self, raw: &str) -> Result<Option<(PathBuf, RelPath)>, ProtocolError> {
        // Written plainly, a drive's path on Windows too.
        let path = Path::new(raw);
        let plain = path.is_absolute()
            && !raw.contains('\0')
            && path
                .components()
                .all(|c| !matches!(c, Component::ParentDir | Component::CurDir));
        let Ok(projects) = self.inner.projects.list() else {
            return Ok(None);
        };
        if !plain {
            return Ok(None);
        }
        for project in projects {
            let Some(folder) = self.inner.attachments.folder(&project.id) else {
                continue;
            };
            let Some(rest) = path.strip_prefix(&folder).ok().and_then(Path::to_str) else {
                continue;
            };
            let name = RelPath::parse(&rest.replace('\\', "/"))?;
            if !name.is_root() && self.inner.attachments.is_plain(&project.id, &name) {
                return Ok(Some((folder, name)));
            }
        }
        Ok(None)
    }

    /// Ovra's data folder, as given and where it leads.
    async fn real_data(&self) -> Vec<PathBuf> {
        let Some(data) = self.data_dir() else {
            return Vec::new();
        };
        let mut both = vec![data.to_path_buf()];
        if let Ok(real) = self.inner.fs.real_path(data.display().to_string()).await {
            both.push(real.path);
        }
        both
    }
}

/// Refuses a path that holds keys, passwords or logins, anywhere on the
/// computer, the system's live files, or Ovra's own `data`.
fn refuse(path: &Path, data: &[PathBuf], raw: &str) -> Result<(), ProtocolError> {
    let held = names(path);
    // `has_root`: on Windows `/proc` has no drive, so is not absolute.
    let system = path.has_root() && held.first().is_some_and(|n| SYSTEM.contains(&n.as_str()));
    if system {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{raw} is a live system file"),
        ));
    }
    let keys = KEYS_IN_HOME.iter().chain(&KEYS_TO_SHOW).any(|entry| {
        let parts = names(Path::new(entry));
        held.windows(parts.len()).any(|w| w == parts.as_slice())
    });
    if keys || crate::context::names_key(&held.join("/")) {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{raw} holds keys or passwords"),
        ));
    }
    if data.iter().any(|data| held.starts_with(&names(data))) {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{raw} is Ovra's own data"),
        ));
    }
    Ok(())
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
