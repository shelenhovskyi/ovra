//! Extensions copied into Ovra's data folder (ADR 0031,
//! `docs/specs/extensions.md`): `<data>/extensions/<id>/` per extension,
//! `.accepted.json` with the person's choices beside them (a dotted name no
//! id can take), `.staging/` for
//! copies on their way in and `.removed/` for what was removed or replaced,
//! both emptied when Ovra starts. Nothing here runs anything.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ovra_services::ext::Accepted;
use ovra_services::path::RelPath;
use ovra_services::protocol::fs::EntryKind;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{ExtFolder, ExtListed, Extensions, Result};

mod pinned;
mod tree;

pub use pinned::PinnedDownloads;

use tree::{io_error, refuse};

const STAGING: &str = ".staging";
const REMOVED: &str = ".removed";
const ACCEPTED: &str = ".accepted.json";

/// The real [`Extensions`] over `<data>/extensions/`.
#[derive(Debug)]
pub struct ExtHost {
    dir: PathBuf,
}

impl ExtHost {
    /// Opens `<data_dir>/extensions/`, emptying what was staged or removed
    /// in an earlier run; what cannot be emptied is logged and left for the
    /// next start. A removal is final then: the data folder
    /// `<data_dir>/ext-data/<id>/` of an extension removed and not added
    /// again goes too, so a later one with the same id inherits nothing.
    pub fn open(data_dir: &Path) -> std::io::Result<Self> {
        let dir = data_dir.join("extensions");
        fs::create_dir_all(&dir)?;
        let host = Self { dir };
        // Older copies sit under names no id can take (no dot).
        let removed = fs::read_dir(host.dir.join(REMOVED)).into_iter().flatten();
        for name in removed.flatten().map(|e| e.file_name()) {
            let Some(id) = name.to_str().filter(|n| n.contains('.')) else {
                continue;
            };
            if !host
                .child(id)
                .is_ok_and(|c| !Self::is_there(&c).unwrap_or(true))
            {
                continue;
            }
            let data = data_dir.join("ext-data").join(id);
            match fs::remove_dir_all(&data) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!("could not remove {}: {e}", data.display());
                }
                _ => {}
            }
        }
        let dir = host.dir;
        for aside in [STAGING, REMOVED] {
            let aside = dir.join(aside);
            match fs::remove_dir_all(&aside) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                    tracing::warn!("could not empty {}: {e}", aside.display());
                }
                _ => {}
            }
        }
        Ok(Self { dir })
    }

    /// A folder inside `name` that nothing else uses.
    fn aside(&self, name: &str) -> Result<PathBuf> {
        let dir = self.dir.join(name);
        fs::create_dir_all(&dir).map_err(|e| io_error(&dir, &e))?;
        Ok(dir.join(unique()))
    }

    /// The extension folder `id`, a direct child of the extensions folder.
    fn child(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty() || id.starts_with('.') || id.contains(['/', '\\', ':', '\0']) {
            return Err(refuse("not an extension's id"));
        }
        Ok(self.dir.join(id))
    }

    /// Whether an extension's folder is at `path`. Anything else there (a
    /// plain file) is refused rather than moved; a link is moved, never
    /// followed.
    fn is_there(path: &Path) -> Result<bool> {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() || meta.file_type().is_symlink() => Ok(true),
            Ok(_) => Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{} is not an extension's folder", path.display()),
            )),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(io_error(path, &e)),
        }
    }

    fn copy_in(&self, folder: &Path, expect: &str, stage: &Path) -> Result<ExtFolder> {
        fs::create_dir(stage).map_err(|e| io_error(stage, &e))?;
        let read = tree::read(folder, Some(stage))?;
        if read.hash != expect {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the folder changed since you looked at it",
            ));
        }
        let dest = self.child(&read.manifest.id)?;
        let old = match Self::is_there(&dest)? {
            true => {
                let old = self.aside(REMOVED)?;
                fs::rename(&dest, &old).map_err(|e| io_error(&dest, &e))?;
                Some(old)
            }
            false => None,
        };
        if let Err(e) = fs::rename(stage, &dest) {
            // Put the old copy back, so a failed update leaves what was there.
            if let Some(old) = old
                && let Err(back) = fs::rename(&old, &dest)
            {
                tracing::error!("could not put {} back: {back}", dest.display());
            }
            return Err(io_error(&dest, &e));
        }
        Ok(read)
    }
}

impl Extensions for ExtHost {
    fn inspect(&self, folder: &Path) -> Result<ExtFolder> {
        tree::read(folder, None)
    }

    fn inspect_draft(&self, root: &Path, folder: &Path) -> Result<ExtFolder> {
        tree::inside(root, folder)?;
        let read = tree::read(folder, None)?;
        // A link put on the way while it was read: what was read may be
        // elsewhere.
        tree::inside(root, folder)?;
        Ok(read)
    }

    fn add(&self, folder: &Path, expect: &str) -> Result<ExtFolder> {
        let stage = self.aside(STAGING)?;
        let added = self.copy_in(folder, expect, &stage);
        if added.is_err() {
            let _ = fs::remove_dir_all(&stage);
        }
        added
    }

    fn list(&self) -> Vec<ExtListed> {
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut listed: Vec<ExtListed> = entries
            .filter_map(|entry| {
                let entry = entry.ok()?;
                let id = entry.file_name().to_str()?.to_owned();
                let meta = fs::symlink_metadata(entry.path()).ok()?;
                if id.starts_with('.') || meta.is_file() {
                    return None;
                }
                let read = if meta.file_type().is_symlink() {
                    Err("its folder is a link".to_owned())
                } else {
                    tree::read(&entry.path(), None)
                        .map_err(|e| e.message)
                        .and_then(|f| match f.manifest.id == id {
                            true => Ok(f),
                            false => Err(format!("its folder holds {}", f.manifest.id)),
                        })
                };
                Some(ExtListed { id, read })
            })
            .collect();
        listed.sort_by(|a, b| a.id.cmp(&b.id));
        listed
    }

    fn remove(&self, id: &str) -> Result<()> {
        let from = self.child(id)?;
        if !Self::is_there(&from)? {
            return Err(ProtocolError::new(ErrorCode::NotFound, format!("no {id}")));
        }
        let to = self.dir.join(REMOVED).join(id);
        if fs::symlink_metadata(&to).is_ok() {
            // Only the last removal can be undone.
            let older = self.aside(REMOVED)?;
            fs::rename(&to, &older).map_err(|e| io_error(&to, &e))?;
        }
        fs::create_dir_all(self.dir.join(REMOVED)).map_err(|e| io_error(&self.dir, &e))?;
        fs::rename(&from, &to).map_err(|e| io_error(&from, &e))
    }

    fn undo_remove(&self, id: &str) -> Result<()> {
        let back = self.child(id)?;
        let from = self.dir.join(REMOVED).join(id);
        if !Self::is_there(&from)? {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!("no removed {id}"),
            ));
        }
        if fs::symlink_metadata(&back).is_ok() {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{id} was added again since"),
            ));
        }
        fs::rename(&from, &back).map_err(|e| io_error(&from, &e))
    }

    fn accepted(&self) -> Result<Accepted> {
        let path = self.dir.join(ACCEPTED);
        match fs::read(&path) {
            // Read as empty, so every extension shows as changed and stays
            // off until the person adds it again.
            Ok(bytes) => Ok(serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                tracing::warn!("{} is unreadable: {e}", path.display());
                Accepted::default()
            })),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Accepted::default()),
            Err(e) => Err(io_error(&path, &e)),
        }
    }

    fn set_accepted(&self, accepted: &Accepted) -> Result<()> {
        let path = self.dir.join(ACCEPTED);
        let bytes = serde_json::to_vec_pretty(accepted)
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?;
        // Written beside it and renamed over it, so a crash leaves the old
        // file or the new one, never half of one.
        let temp = self.dir.join(format!("{ACCEPTED}.{}", unique()));
        let write = || -> std::io::Result<()> {
            let mut file = fs::File::create(&temp)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            fs::rename(&temp, &path)
        };
        write().map_err(|e| {
            let _ = fs::remove_file(&temp);
            io_error(&path, &e)
        })
    }

    fn read_file(&self, id: &str, path: &RelPath) -> Result<Vec<u8>> {
        if path.is_root() {
            return Err(refuse("not a file"));
        }
        tree::read_one(&self.child(id)?, path.as_str())
    }

    fn read_plain(&self, root: &Path, folder: &Path, path: &RelPath) -> Result<Vec<u8>> {
        if path.is_root() {
            return Err(refuse("not a file"));
        }
        // Every folder from `root` on is opened from the one before it,
        // following no link, so none swapped in after a check is followed.
        let rel = format!("{}{}", under(root, folder)?, path.as_str());
        tree::read_one(root, &rel)
    }

    fn list_plain(&self, root: &Path, path: &RelPath) -> Result<Vec<(String, EntryKind)>> {
        tree::list_one(root, path.as_str())
    }
}

/// `folder` below `root` as `a/b/` (empty for `root` itself): plain names
/// only.
fn under(root: &Path, folder: &Path) -> Result<String> {
    let outside = || refuse("the folder is not inside yours");
    let rest = folder.strip_prefix(root).map_err(|_| outside())?;
    let mut rel = String::new();
    for part in rest.components() {
        let std::path::Component::Normal(name) = part else {
            return Err(outside());
        };
        rel.push_str(name.to_str().ok_or_else(outside)?);
        rel.push('/');
    }
    Ok(rel)
}

/// A name no other call of this process uses.
fn unique() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}-{n}", std::process::id())
}

#[cfg(test)]
mod tests;
