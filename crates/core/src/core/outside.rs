//! Files and folders outside every project that a link the person pressed
//! names (`fs.read_outside`, `open.*_outside`). Only the window asks: the
//! phone cannot (`companion.rs`), and no agent tool reaches these. The
//! person reads as themselves, so any place on the computer opens, except
//! keys and logins and Ovra's own data, judged where the link leads.

use std::path::{Component, Path, PathBuf};

use super::Core;
use crate::path::RelPath;
use crate::protected::KEYS_IN_HOME;
use crate::protocol::{ErrorCode, ProtocolError};

impl Core {
    /// The place `raw` names, as the folder it is in, its name there and
    /// whether it is a folder itself. `raw` is absolute or starts with `~/`
    /// (the home folder), written plainly: no `.`, `..` or empty part, but
    /// one `/` may end a folder. The services resolve the name again under
    /// that folder and refuse it when a link leads it out.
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
        refuse_keys(Path::new(parts), self.data_dir(), raw)?;
        let real = self.inner.fs.real_path(given.to_owned()).await?;
        refuse_keys(&real.path, self.data_dir(), raw)?;
        let (Some(folder), Some(name)) = (real.path.parent(), real.path.file_name()) else {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "name a file or folder",
            ));
        };
        let name = RelPath::parse(&name.to_string_lossy())?;
        Ok((folder.to_path_buf(), name, real.folder))
    }
}

/// Refuses a path that holds keys, passwords or logins, anywhere on the
/// computer ([`KEYS_IN_HOME`] as a run of folder names, and what
/// [`crate::context::names_key`] counts), or Ovra's own `data`.
fn refuse_keys(path: &Path, data: Option<&Path>, raw: &str) -> Result<(), ProtocolError> {
    let names: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(name) => Some(name.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let keys = KEYS_IN_HOME.iter().any(|entry| {
        let parts: Vec<String> = entry.split('/').map(str::to_lowercase).collect();
        names.windows(parts.len()).any(|w| w == parts.as_slice())
    });
    if keys || crate::context::names_key(&names.join("/")) {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{raw} holds keys or passwords"),
        ));
    }
    let lower = |p: &Path| p.to_string_lossy().to_lowercase();
    if data.is_some_and(|data| {
        let (path, data) = (lower(path), lower(data));
        path == data || path.starts_with(&format!("{}/", data.trim_end_matches('/')))
    }) {
        return Err(ProtocolError::new(
            ErrorCode::Forbidden,
            format!("{raw} is Ovra's own data"),
        ));
    }
    Ok(())
}
