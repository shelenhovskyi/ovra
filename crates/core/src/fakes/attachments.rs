use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::path::RelPath;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{AttachmentFile, Attachments, Result};

use super::lock;

/// Each file by project and path: its bytes and when it was last used.
type Files = BTreeMap<(ProjectId, String), (Vec<u8>, u64)>;
/// Old in-project folders: each one's files by name.
type OldFolders = BTreeMap<PathBuf, Vec<(String, Vec<u8>)>>;

/// Attachments in memory, under the made-up folder [`Self::ROOT`], with a
/// clock the test moves ([`Self::set_now`]).
#[derive(Debug, Default)]
pub struct MemoryAttachments {
    files: Mutex<Files>,
    /// Old in-project folders [`Attachments::adopt`] finds: each one's
    /// files by name.
    old: Mutex<OldFolders>,
    now: AtomicU64,
}

impl MemoryAttachments {
    pub const ROOT: &'static str = crate::test_path!("/data/attachments");

    /// Unix milliseconds the next write or touch counts as.
    pub fn set_now(&self, ms: u64) {
        self.now.store(ms, Ordering::Relaxed);
    }

    /// An old `.ovra-attachments` folder at `from` holding `name`.
    pub fn put_old(&self, from: &Path, name: &str, bytes: &[u8]) {
        lock(&self.old)
            .entry(from.to_path_buf())
            .or_default()
            .push((name.to_owned(), bytes.to_vec()));
    }

    /// Whether the old folder `from` is still there.
    pub fn has_old(&self, from: &Path) -> bool {
        lock(&self.old).contains_key(from)
    }

    /// The names of `project`'s files.
    pub fn names(&self, project: &ProjectId) -> Vec<String> {
        lock(&self.files)
            .keys()
            .filter(|(p, _)| p == project)
            .map(|(_, name)| name.clone())
            .collect()
    }

    /// When `path` of `project` was last used.
    pub fn used_ms(&self, project: &ProjectId, path: &str) -> Option<u64> {
        lock(&self.files)
            .get(&(project.clone(), path.to_owned()))
            .map(|(_, used)| *used)
    }

    fn now(&self) -> u64 {
        self.now.load(Ordering::Relaxed)
    }
}

fn missing(path: &RelPath) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("{path} is not there"))
}

impl Attachments for MemoryAttachments {
    fn folder(&self, project: &ProjectId) -> Option<PathBuf> {
        Some(Path::new(Self::ROOT).join(&project.0))
    }

    fn make_folder(&self, _: &ProjectId) -> Result<()> {
        Ok(())
    }

    fn create(&self, project: &ProjectId, path: &RelPath, bytes: &[u8]) -> Result<()> {
        let mut files = lock(&self.files);
        let key = (project.clone(), path.as_str().to_owned());
        if files.contains_key(&key) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{path} exists"),
            ));
        }
        files.insert(key, (bytes.to_vec(), self.now()));
        Ok(())
    }

    fn is_plain(&self, project: &ProjectId, path: &RelPath) -> bool {
        let files = lock(&self.files);
        let dir = format!("{}/", path.as_str());
        path.is_root()
            || files
                .keys()
                .any(|(p, name)| p == project && (name == path.as_str() || name.starts_with(&dir)))
    }

    fn read(&self, project: &ProjectId, path: &RelPath) -> Result<Vec<u8>> {
        lock(&self.files)
            .get(&(project.clone(), path.as_str().to_owned()))
            .map(|(bytes, _)| bytes.clone())
            .ok_or_else(|| missing(path))
    }

    fn touch(&self, project: &ProjectId, path: &RelPath) -> Result<()> {
        let now = self.now();
        lock(&self.files)
            .get_mut(&(project.clone(), path.as_str().to_owned()))
            .map(|(_, used)| *used = now)
            .ok_or_else(|| missing(path))
    }

    fn list(&self) -> Result<Vec<AttachmentFile>> {
        Ok(lock(&self.files)
            .iter()
            .filter_map(|((project, path), (bytes, used))| {
                Some(AttachmentFile {
                    project: project.clone(),
                    path: RelPath::parse(path).ok()?,
                    bytes: bytes.len() as u64,
                    used_ms: *used,
                })
            })
            .collect())
    }

    fn remove(&self, project: &ProjectId, paths: &[RelPath]) -> Result<()> {
        let mut files = lock(&self.files);
        for path in paths {
            files.remove(&(project.clone(), path.as_str().to_owned()));
        }
        Ok(())
    }

    fn adopt(&self, project: &ProjectId, from: &Path) -> Result<usize> {
        let Some(old) = lock(&self.old).remove(from) else {
            return Ok(0);
        };
        let now = self.now();
        let mut files = lock(&self.files);
        let mut moved = 0;
        for (name, bytes) in old {
            if name == ".gitignore" {
                continue;
            }
            let mut n = 1;
            let mut taken = name.clone();
            while files.contains_key(&(project.clone(), taken.clone())) {
                n += 1;
                taken = format!("{name}-{n}");
            }
            files.insert((project.clone(), taken), (bytes, now));
            moved += 1;
        }
        Ok(moved)
    }
}
