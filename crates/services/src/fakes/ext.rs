use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use sha2::{Digest, Sha256};

use crate::ext::accepted::Accepted;
use crate::ext::manifest::{MANIFEST_FILE, Manifest};
use crate::path::RelPath;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::{ExtFolder, ExtListed, Extensions, Result};

use super::{lock, not_found};

type Files = BTreeMap<String, Vec<u8>>;

/// Extensions in memory: folders the person could pick (`put_folder`),
/// the copies in Ovra's extensions folder and the accepted choices.
#[derive(Debug, Default)]
pub struct FakeExtensions {
    folders: Mutex<BTreeMap<PathBuf, Files>>,
    installed: Mutex<BTreeMap<String, std::result::Result<ExtFolder, String>>>,
    removed: Mutex<BTreeMap<String, std::result::Result<ExtFolder, String>>>,
    accepted: Mutex<Accepted>,
    /// The files of each added extension, for `read_file`.
    files: Mutex<BTreeMap<String, Files>>,
    /// Paths that are links (`put_link`), for `inspect_draft`.
    links: Mutex<Vec<PathBuf>>,
}

impl FakeExtensions {
    /// A folder at `path` holding `files` (relative path, content).
    pub fn put_folder(&self, path: impl Into<PathBuf>, files: &[(&str, &[u8])]) {
        let files = files
            .iter()
            .map(|(name, bytes)| ((*name).to_owned(), bytes.to_vec()))
            .collect();
        lock(&self.folders).insert(path.into(), files);
    }

    /// Makes `path` a link: a draft read through it is refused.
    pub fn put_link(&self, path: impl Into<PathBuf>) {
        lock(&self.links).push(path.into());
    }

    /// Puts `read` in Ovra's extensions folder as `id`, as if its files
    /// changed or were copied there behind Ovra's back.
    pub fn put_installed(&self, id: &str, read: std::result::Result<ExtFolder, String>) {
        lock(&self.installed).insert(id.to_owned(), read);
    }

    fn read(&self, folder: &Path) -> Result<ExtFolder> {
        let folders = lock(&self.folders);
        let files = folders
            .get(folder)
            .ok_or_else(|| not_found(folder.display()))?;
        let manifest = files.get(MANIFEST_FILE).ok_or_else(|| {
            ProtocolError::new(ErrorCode::BadRequest, format!("no {MANIFEST_FILE}"))
        })?;
        let manifest = Manifest::parse(manifest, false)
            .map_err(|e| ProtocolError::new(ErrorCode::BadRequest, e.0))?;
        let mut hash = Sha256::new();
        for (name, bytes) in files {
            hash.update(name.as_bytes());
            hash.update([0]);
            hash.update((bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        }
        Ok(ExtFolder {
            manifest,
            hash: format!("{:x}", hash.finalize()),
            files: files.len(),
            bytes: files.values().map(|b| b.len() as u64).sum(),
        })
    }
}

impl Extensions for FakeExtensions {
    fn inspect(&self, folder: &Path) -> Result<ExtFolder> {
        self.read(folder)
    }

    fn inspect_draft(&self, root: &Path, folder: &Path) -> Result<ExtFolder> {
        let inside = folder.strip_prefix(root).is_ok_and(|rest| {
            !rest.as_os_str().is_empty()
                && !lock(&self.links)
                    .iter()
                    .any(|link| link.starts_with(root) && folder.starts_with(link))
        });
        if !inside {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "the folder is not inside yours, or a link is on the way to it",
            ));
        }
        self.read(folder)
    }

    fn add(&self, folder: &Path, expect: &str) -> Result<ExtFolder> {
        let read = self.read(folder)?;
        if read.hash != expect {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the folder changed since you looked at it",
            ));
        }
        lock(&self.installed).insert(read.manifest.id.clone(), Ok(read.clone()));
        if let Some(files) = lock(&self.folders).get(folder) {
            lock(&self.files).insert(read.manifest.id.clone(), files.clone());
        }
        Ok(read)
    }

    fn list(&self) -> Vec<ExtListed> {
        lock(&self.installed)
            .iter()
            .map(|(id, read)| ExtListed {
                id: id.clone(),
                read: read.clone(),
            })
            .collect()
    }

    fn remove(&self, id: &str) -> Result<()> {
        let read = lock(&self.installed)
            .remove(id)
            .ok_or_else(|| not_found(id))?;
        lock(&self.removed).insert(id.to_owned(), read);
        Ok(())
    }

    fn undo_remove(&self, id: &str) -> Result<()> {
        let read = lock(&self.removed)
            .remove(id)
            .ok_or_else(|| not_found(id))?;
        lock(&self.installed).insert(id.to_owned(), read);
        Ok(())
    }

    fn accepted(&self) -> Result<Accepted> {
        Ok(lock(&self.accepted).clone())
    }

    fn set_accepted(&self, accepted: &Accepted) -> Result<()> {
        *lock(&self.accepted) = accepted.clone();
        Ok(())
    }

    /// Reads `path` from the files [`FakeExtensions::put_folder`] gave
    /// `folder`; a link (`put_link`) at the file or on the way is refused.
    fn read_plain(&self, _root: &Path, folder: &Path, path: &RelPath) -> Result<Vec<u8>> {
        let mut at = folder.to_path_buf();
        for part in path.as_str().split('/') {
            at.push(part);
            if lock(&self.links).contains(&at) {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    format!("{path} goes through a link"),
                ));
            }
        }
        lock(&self.folders)
            .get(folder)
            .and_then(|files| files.get(path.as_str()))
            .cloned()
            .ok_or_else(|| not_found(path.as_str()))
    }

    /// Lists folder `path` of the files `put_folder` gave `root`; a link
    /// (`put_link`) on the way is refused, one among the entries listed.
    fn list_plain(
        &self,
        root: &Path,
        path: &RelPath,
    ) -> Result<Vec<(String, crate::protocol::fs::EntryKind)>> {
        use crate::protocol::fs::EntryKind;
        let links = lock(&self.links).clone();
        let mut at = root.to_path_buf();
        for part in path.as_str().split('/').filter(|p| !p.is_empty()) {
            at.push(part);
            if links.contains(&at) {
                return Err(ProtocolError::new(
                    ErrorCode::Forbidden,
                    format!("{path} goes through a link"),
                ));
            }
        }
        let prefix = if path.is_root() {
            String::new()
        } else {
            format!("{path}/")
        };
        let mut entries = BTreeMap::new();
        for name in lock(&self.folders)
            .get(root)
            .into_iter()
            .flat_map(|f| f.keys())
        {
            let Some(rest) = name.strip_prefix(&prefix) else {
                continue;
            };
            let (first, kind) = match rest.split_once('/') {
                Some((dir, _)) => (dir, EntryKind::Dir),
                None => (rest, EntryKind::File),
            };
            let kind = if links.contains(&at.join(first)) {
                EntryKind::Symlink
            } else {
                kind
            };
            entries.insert(first.to_owned(), kind);
        }
        Ok(entries.into_iter().collect())
    }

    fn read_file(&self, id: &str, path: &RelPath) -> Result<Vec<u8>> {
        lock(&self.files)
            .get(id)
            .and_then(|files| files.get(path.as_str()))
            .cloned()
            .ok_or_else(|| not_found(path.as_str()))
    }
}
