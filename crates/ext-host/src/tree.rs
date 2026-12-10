//! Reading an extension's folder: every entry checked without following a
//! link, the limits counted while walking and again while reading, and a
//! hash of every file's path and bytes in path order.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::Path;

use ovra_services::ext::{MANIFEST_FILE, MAX_MANIFEST_BYTES, Manifest, folder_path_ok};
use ovra_services::protocol::fs::EntryKind;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{ExtFolder, Result};
use sha2::{Digest, Sha256};

/// Files and folders in one extension.
pub(crate) const MAX_FILES: usize = 2_000;
/// Bytes of all its files.
pub(crate) const MAX_BYTES: u64 = 50 * 1024 * 1024;

pub(crate) fn refuse(why: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}

pub(crate) fn io_error(path: &Path, e: &std::io::Error) -> ProtocolError {
    let code = match e.kind() {
        std::io::ErrorKind::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::Internal,
    };
    ProtocolError::new(code, format!("{}: {e}", path.display()))
}

#[cfg(unix)]
#[path = "tree/unix.rs"]
mod sys;

#[cfg(not(unix))]
#[path = "tree/other.rs"]
mod sys;

use sys::{FileId, Root, same_file};

/// One entry, as looked at without following a link.
#[derive(Debug)]
pub(crate) enum Kind {
    Dir,
    File {
        len: u64,
        /// More than one name for the same file: a change through the
        /// other name would change this one.
        hard_linked: bool,
        id: FileId,
    },
    Link,
    Other,
}

struct Entry {
    rel: String,
    id: FileId,
}

/// Reads the extension in `folder` and, with `into`, copies its files
/// there as it reads them, so the copy is exactly what was hashed.
pub(crate) fn read(folder: &Path, into: Option<&Path>) -> Result<ExtFolder> {
    let top = fs::symlink_metadata(folder).map_err(|e| io_error(folder, &e))?;
    if top.file_type().is_symlink() {
        return Err(refuse(
            "the folder is a link; choose the folder it points to",
        ));
    }
    if !top.is_dir() {
        return Err(refuse("that is not a folder"));
    }
    match fs::symlink_metadata(folder.join(MANIFEST_FILE)) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_MANIFEST_BYTES as u64 => {}
        Ok(meta) if meta.is_file() => {
            return Err(refuse(format!("{MANIFEST_FILE} is over 256 KiB")));
        }
        Ok(_) => return Err(refuse(format!("{MANIFEST_FILE} is not a file"))),
        Err(_) => return Err(refuse(format!("the folder has no {MANIFEST_FILE}"))),
    }
    let root = Root::open(folder).map_err(|e| io_error(folder, &e))?;
    let entries = walk(&root, folder)?;
    let mut hash = Sha256::new();
    let mut bytes_in_all = 0;
    let mut manifest = None;
    for entry in &entries {
        let bytes = read_file(&root, entry, MAX_BYTES - bytes_in_all)?;
        let len = bytes.len() as u64;
        bytes_in_all += len;
        hash.update(entry.rel.as_bytes());
        hash.update([0]);
        hash.update(len.to_le_bytes());
        hash.update(&bytes);
        if entry.rel == MANIFEST_FILE {
            let parsed = Manifest::parse(&bytes, false).map_err(|e| refuse(e.0))?;
            manifest = Some(parsed);
        }
        if let Some(into) = into {
            copy(into, &entry.rel, &bytes)?;
        }
    }
    let manifest = manifest.ok_or_else(|| refuse(format!("the folder has no {MANIFEST_FILE}")))?;
    Ok(ExtFolder {
        manifest,
        hash: format!("{:x}", hash.finalize()),
        files: entries.len(),
        bytes: bytes_in_all,
    })
}

/// Refuses `folder` unless it is below `root`, every folder on the way
/// (from `root`'s child to `folder` itself) a real folder and not a link,
/// and it resolves to the same place as `root` with its path joined on.
pub(crate) fn inside(root: &Path, folder: &Path) -> Result<()> {
    let outside = || refuse("the folder is not inside yours, or a link is on the way to it");
    let rest = folder.strip_prefix(root).map_err(|_| outside())?;
    let mut at = root.to_path_buf();
    let mut parts = 0;
    for part in rest.components() {
        let std::path::Component::Normal(name) = part else {
            return Err(outside());
        };
        at.push(name);
        parts += 1;
        let meta = fs::symlink_metadata(&at).map_err(|e| io_error(&at, &e))?;
        if !meta.is_dir() {
            return Err(outside());
        }
    }
    let real_root = fs::canonicalize(root).map_err(|e| io_error(root, &e))?;
    let real = fs::canonicalize(folder).map_err(|e| io_error(folder, &e))?;
    if parts == 0 || real != real_root.join(rest) {
        return Err(outside());
    }
    Ok(())
}

/// The bytes of the one file `rel` in `folder`: no link on the way or at
/// the end, a plain file with one name, at most [`MAX_BYTES`].
pub(crate) fn read_one(folder: &Path, rel: &str) -> Result<Vec<u8>> {
    let top = fs::symlink_metadata(folder).map_err(|e| io_error(folder, &e))?;
    if !top.is_dir() {
        return Err(refuse("its folder is a link"));
    }
    let root = Root::open(folder).map_err(|e| io_error(folder, &e))?;
    let not_found = || ProtocolError::new(ErrorCode::NotFound, format!("{rel} not found"));
    let file = match root.open_file(rel) {
        Ok((
            file,
            Kind::File {
                hard_linked: false, ..
            },
        )) => file,
        Ok(_) => return Err(refuse(format!("{rel} is not a plain file"))),
        Err(_) => return Err(not_found()),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(Path::new(rel), &e))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(refuse("larger than 50 MiB"));
    }
    Ok(bytes)
}

/// The entries of the folder `rel` in `root`, each folder on the way
/// opened from the one before it following no link; a link among them is
/// listed as one.
pub(crate) fn list_one(root: &Path, rel: &str) -> Result<Vec<(String, EntryKind)>> {
    let top = fs::symlink_metadata(root).map_err(|e| io_error(root, &e))?;
    if !top.is_dir() {
        return Err(refuse("the folder is a link"));
    }
    let opened = Root::open(root).map_err(|e| io_error(root, &e))?;
    let listed = opened.list(rel).map_err(|e| io_error(Path::new(rel), &e))?;
    Ok(listed
        .into_iter()
        .filter_map(|(name, kind)| {
            let kind = match kind {
                Kind::Dir => EntryKind::Dir,
                Kind::File { .. } => EntryKind::File,
                Kind::Link => EntryKind::Symlink,
                Kind::Other => return None,
            };
            Some((name.to_string_lossy().into_owned(), kind))
        })
        .collect())
}

/// Writes one file of the copy; a name that is already there (two that
/// differ only in case, on a disk that does not tell them apart) is refused.
fn copy(into: &Path, rel: &str, bytes: &[u8]) -> Result<()> {
    let to = into.join(rel);
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| io_error(parent, &e))?;
    }
    let mut file = match OpenOptions::new().write(true).create_new(true).open(&to) {
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            return Err(refuse(format!("{rel}: two names that differ only in case")));
        }
        file => file.map_err(|e| io_error(&to, &e))?,
    };
    file.write_all(bytes).map_err(|e| io_error(&to, &e))
}

/// Every file under `root`, sorted by path. A `.git` folder is left out;
/// a link, a special file, a hard-linked file, a name a manifest could not
/// use, two names that differ only in case or a tree over the limits
/// refuses the whole folder.
fn walk(root: &Root, path: &Path) -> Result<Vec<Entry>> {
    let mut files = Vec::new();
    let mut seen = HashSet::new();
    let mut dirs = vec![String::new()];
    let mut count = 0;
    let mut bytes = 0;
    while let Some(dir) = dirs.pop() {
        let at = path.join(&dir);
        for (name, kind) in root.list(&dir).map_err(|e| io_error(&at, &e))? {
            let Some(name) = name.to_str() else {
                return Err(refuse(format!("{dir}: a name that is not plain text")));
            };
            if name == ".git" {
                continue;
            }
            let rel = if dir.is_empty() {
                name.to_owned()
            } else {
                format!("{dir}/{name}")
            };
            if !folder_path_ok(&rel) {
                return Err(refuse(format!(
                    "{rel}: names use only letters, digits, . _ - (8 folders deep at most)"
                )));
            }
            if !seen.insert(rel.to_ascii_lowercase()) {
                return Err(refuse(format!("{rel}: two names that differ only in case")));
            }
            count += 1;
            if count > MAX_FILES {
                return Err(refuse("more than 2,000 files"));
            }
            match kind {
                Kind::Link => return Err(refuse(format!("{rel} is a link"))),
                Kind::Dir => dirs.push(rel),
                Kind::File {
                    hard_linked: true, ..
                } => return Err(refuse(format!("{rel} is a hard link"))),
                Kind::File { len, id, .. } => {
                    bytes += len;
                    if bytes > MAX_BYTES {
                        return Err(refuse("larger than 50 MiB"));
                    }
                    files.push(Entry { rel, id });
                }
                Kind::Other => return Err(refuse(format!("{rel} is not a file or folder"))),
            }
        }
    }
    files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(files)
}

/// The file's bytes, at most `room` of them; refused when it is no longer
/// the plain file the walk saw (swapped for a link, a pipe or another file
/// meanwhile).
fn read_file(root: &Root, entry: &Entry, room: u64) -> Result<Vec<u8>> {
    let changed = || refuse(format!("{} changed while it was read", entry.rel));
    let file = match root.open_file(&entry.rel) {
        Ok((
            file,
            Kind::File {
                hard_linked: false,
                id,
                ..
            },
        )) if same_file(&id, &entry.id) => file,
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(io_error(Path::new(&entry.rel), &e));
        }
        _ => return Err(changed()),
    };
    let mut bytes = Vec::new();
    file.take(room + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| io_error(Path::new(&entry.rel), &e))?;
    if bytes.len() as u64 > room {
        return Err(refuse("larger than 50 MiB"));
    }
    Ok(bytes)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;
    use std::os::unix::fs::symlink;

    use super::{Kind, Root};

    #[test]
    fn a_file_is_not_opened_through_a_link_on_the_way() {
        let temp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let outside = temp.path().join("outside");
        let root = temp.path().join("root");
        for dir in [&outside, &root.join("real")] {
            fs::create_dir_all(dir).unwrap_or_else(|e| panic!("{e}"));
        }
        fs::write(outside.join("key"), "x").unwrap_or_else(|e| panic!("{e}"));
        fs::write(root.join("real/key"), "x").unwrap_or_else(|e| panic!("{e}"));
        symlink(&outside, root.join("view")).unwrap_or_else(|e| panic!("{e}"));
        symlink(outside.join("key"), root.join("real/linked")).unwrap_or_else(|e| panic!("{e}"));
        let opened = Root::open(&root).unwrap_or_else(|e| panic!("{e}"));
        assert!(opened.open_file("real/key").is_ok());
        assert!(opened.open_file("view/key").is_err());
        assert!(opened.open_file("real/linked").is_err());
        assert!(opened.list("view").is_err());
        assert!(Root::open(&root.join("view")).is_err());
    }

    #[test]
    fn a_pipe_is_opened_without_waiting_and_is_not_a_file() {
        let temp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let pipe = temp.path().join("pipe");
        // `mkfifo`, not rustix's mknodat: rustix has no mknodat on macOS.
        let made = std::process::Command::new("mkfifo").arg(&pipe).status();
        assert!(made.as_ref().is_ok_and(|s| s.success()), "{made:?}");
        let opened = Root::open(temp.path()).unwrap_or_else(|e| panic!("{e}"));
        let kind = opened.open_file("pipe").map(|(_, kind)| kind);
        assert!(matches!(kind, Ok(Kind::Other)), "{kind:?}");
    }
}
