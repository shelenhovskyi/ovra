//! The person's pasted and dropped files in Ovra's data folder
//! (`docs/specs/attachments.md`): one folder per project under one root.
//! Nothing here follows a link: what is read, touched or removed must be a
//! plain file inside the project's folder.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ovra_services::path::RelPath;
use ovra_services::protocol::projects::ProjectId;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{AttachmentFile, Attachments, Result};

use crate::resolve::io_error;

/// The real attachments store.
#[derive(Debug)]
pub struct AttachmentFolders {
    root: PathBuf,
}

impl AttachmentFolders {
    /// Attachments under `root` (Ovra's `<data>/attachments`).
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    /// The project's folder; `None` for an id that is not a plain name.
    fn of(&self, project: &ProjectId) -> Option<PathBuf> {
        let plain = !project.0.is_empty()
            && project.0.len() <= 64
            && project
                .0
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
        plain.then(|| self.root.join(&project.0))
    }

    fn folder_of(&self, project: &ProjectId) -> Result<PathBuf> {
        self.of(project).ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::BadRequest,
                format!("{} is not a project Ovra keeps attachments for", project.0),
            )
        })
    }

    /// The project's folder, made (only its owner may read it).
    fn made(&self, project: &ProjectId) -> Result<PathBuf> {
        let folder = self.folder_of(project)?;
        for dir in [&self.root, &folder] {
            match fs::symlink_metadata(dir) {
                Ok(meta) if meta.is_dir() => {}
                Ok(_) => return Err(not_plain(dir.display())),
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    make_dir(dir).map_err(|e| io_error(dir.display(), &e))?;
                }
                Err(e) => return Err(io_error(dir.display(), &e)),
            }
        }
        Ok(folder)
    }

    /// The plain file `path` of the project's folder: no part of the way to
    /// it is a link.
    fn file(&self, project: &ProjectId, path: &RelPath) -> Result<PathBuf> {
        self.plain(project, path, false)
    }

    /// The plain file (or, with `dirs`, folder) `path` of the project's
    /// folder, which no link leads to.
    fn plain(&self, project: &ProjectId, path: &RelPath, dirs: bool) -> Result<PathBuf> {
        let folder = self.folder_of(project)?;
        let full = path.under(&folder);
        let mut at = self.root.clone();
        for part in full.strip_prefix(&self.root).unwrap_or(&full).components() {
            at.push(part);
            let meta = fs::symlink_metadata(&at).map_err(|e| io_error(path, &e))?;
            let last = at == full;
            let kind_ok = if last {
                meta.is_file() || (dirs && meta.is_dir())
            } else {
                meta.is_dir()
            };
            if meta.file_type().is_symlink() || !kind_ok {
                return Err(not_plain(path));
            }
        }
        Ok(full)
    }
}

fn not_plain(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Forbidden,
        format!("{what} is not a plain file or folder of the attachments"),
    )
}

#[cfg(unix)]
fn make_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;
    fs::DirBuilder::new().mode(0o700).create(dir)
}

#[cfg(not(unix))]
fn make_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir(dir)
}

fn ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

impl Attachments for AttachmentFolders {
    fn folder(&self, project: &ProjectId) -> Option<PathBuf> {
        self.of(project)
    }

    fn make_folder(&self, project: &ProjectId) -> Result<()> {
        self.made(project).map(|_| ())
    }

    fn create(&self, project: &ProjectId, path: &RelPath, bytes: &[u8]) -> Result<()> {
        let folder = self.made(project)?;
        crate::edit::create_file(&folder, path, bytes)
    }

    fn is_plain(&self, project: &ProjectId, path: &RelPath) -> bool {
        self.plain(project, path, true).is_ok()
    }

    fn read(&self, project: &ProjectId, path: &RelPath) -> Result<Vec<u8>> {
        let file = self.file(project, path)?;
        fs::read(&file).map_err(|e| io_error(path, &e))
    }

    fn touch(&self, project: &ProjectId, path: &RelPath) -> Result<()> {
        let file = self.file(project, path)?;
        fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .and_then(|f| f.set_modified(SystemTime::now()))
            .map_err(|e| io_error(path, &e))
    }

    fn list(&self) -> Result<Vec<AttachmentFile>> {
        let projects = match fs::read_dir(&self.root) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io_error(self.root.display(), &e)),
        };
        let mut files = Vec::new();
        for entry in projects.flatten() {
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let project = ProjectId(name);
            if self.of(&project).is_none() || !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            walk(&entry.path(), "", &mut |path, meta| {
                if let Ok(path) = RelPath::parse(path) {
                    files.push(AttachmentFile {
                        project: project.clone(),
                        path,
                        bytes: meta.len(),
                        used_ms: meta.modified().map_or(0, ms),
                    });
                }
            });
        }
        Ok(files)
    }

    fn remove(&self, project: &ProjectId, paths: &[RelPath]) -> Result<()> {
        let folder = self.folder_of(project)?;
        for path in paths {
            let file = match self.file(project, path) {
                Ok(file) => file,
                Err(e) if e.code == ErrorCode::NotFound => continue,
                Err(e) => return Err(e),
            };
            fs::remove_file(&file).map_err(|e| io_error(path, &e))?;
            // Folders a drop made, left empty.
            let mut dir = file.parent();
            while let Some(at) = dir.filter(|d| d.starts_with(&folder) && *d != folder) {
                if fs::remove_dir(at).is_err() {
                    break;
                }
                dir = at.parent();
            }
        }
        Ok(())
    }

    fn adopt(&self, project: &ProjectId, from: &Path) -> Result<usize> {
        // Renamed aside first: a rename moves a link itself, never what it
        // leads to, so what is checked below is what gets moved, even if
        // something swaps the old folder for a link meanwhile.
        let Some(name) = from.file_name() else {
            return Ok(0);
        };
        let mut aside_name = name.to_os_string();
        aside_name.push(".moving");
        let aside = from.with_file_name(aside_name);
        match fs::rename(from, &aside) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(io_error(from.display(), &e)),
        }
        let put_back = || {
            if fs::symlink_metadata(from).is_err() {
                let _ = fs::rename(&aside, from);
            }
        };
        // A link or a file by that name is not Ovra's folder.
        if !fs::symlink_metadata(&aside).is_ok_and(|m| m.is_dir()) {
            put_back();
            return Ok(0);
        }
        let folder = match self.made(project) {
            Ok(folder) => folder,
            Err(e) => {
                put_back();
                return Err(e);
            }
        };
        let mut moved = 0;
        if let Ok(entries) = fs::read_dir(&aside) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if name == ".gitignore" || !(kind.is_file() || kind.is_dir()) {
                    continue;
                }
                let Some(target) = vacant(&folder, &name.to_string_lossy()) else {
                    continue;
                };
                moved += move_plain(&entry.path(), &target);
            }
        }
        // Ovra's own `.gitignore` goes with the folder, once nothing else is
        // left in it.
        let ignore = aside.join(".gitignore");
        if fs::read(&ignore).is_ok_and(|text| text == b"*\n")
            && fs::read_dir(&aside)
                .is_ok_and(|mut rest| rest.all(|e| e.is_ok_and(|e| e.file_name() == ".gitignore")))
        {
            let _ = fs::remove_file(&ignore);
        }
        if fs::remove_dir(&aside).is_err() {
            // What could not move stays where the person had it.
            put_back();
        }
        Ok(moved)
    }
}

/// A free path for `name` in `folder`: the name, else `name-2.ext` and on.
fn vacant(folder: &Path, name: &str) -> Option<PathBuf> {
    (1..=100).find_map(|n| {
        let numbered = if n == 1 {
            name.to_owned()
        } else {
            match name.rfind('.').filter(|&dot| dot > 0) {
                Some(dot) => format!("{}-{n}{}", &name[..dot], &name[dot..]),
                None => format!("{name}-{n}"),
            }
        };
        let path = folder.join(numbered);
        fs::symlink_metadata(&path).is_err().then_some(path)
    })
}

/// Moves the plain file or folder `from` to `to` (which is free), file by
/// file, each marked used now, so clean-up counts a moved file from its
/// move. Links and special files stay where they are, and so does a folder
/// left with one. How many files moved.
fn move_plain(from: &Path, to: &Path) -> usize {
    let Ok(meta) = fs::symlink_metadata(from) else {
        return 0;
    };
    if meta.is_file() {
        let moved = fs::rename(from, to).is_ok()
            || (fs::copy(from, to).is_ok() && fs::remove_file(from).is_ok());
        if !moved {
            let _ = fs::remove_file(to);
            return 0;
        }
        let _ = fs::OpenOptions::new()
            .write(true)
            .open(to)
            .and_then(|f| f.set_modified(SystemTime::now()));
        return 1;
    }
    if !meta.is_dir() || make_dir(to).is_err() {
        return 0;
    }
    let mut moved = 0;
    if let Ok(entries) = fs::read_dir(from) {
        for entry in entries.flatten() {
            moved += move_plain(&entry.path(), &to.join(entry.file_name()));
        }
    }
    let _ = fs::remove_dir(from);
    let _ = fs::remove_dir(to);
    moved
}

/// Calls `found` with each plain file under `dir`, by its path from there.
fn walk(dir: &Path, prefix: &str, found: &mut dyn FnMut(&str, &fs::Metadata)) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        let Ok(meta) = fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.is_file() {
            found(&path, &meta);
        } else if meta.is_dir() {
            walk(&entry.path(), &path, found);
        }
    }
}

#[cfg(test)]
mod tests;
