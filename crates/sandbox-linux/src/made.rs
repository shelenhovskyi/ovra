//! The protected folders and files sessions made in one work dir, and when
//! they go away again.
//!
//! Linux lets a process remove an empty folder or a file that is a mount
//! point in another mount namespace, and detaches the bind there. So one made
//! for one sandbox and bound read-only in every sandbox of that work dir
//! is removed only after the last of them has ended: each holds a shared
//! `flock` on the work dir's record (in Ovra's data folder, hidden from
//! every sandbox) while it runs, and whoever gets it exclusively once its
//! own sandbox has ended removes the folders the record lists.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Seek as _, Write as _};
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};

/// The record of the work dir named `key`, under Ovra's data folder.
pub(crate) fn record_of(data_dir: &Path, key: &str) -> PathBuf {
    data_dir.join("sandbox-made").join(key)
}

/// Opens the record, making it if missing, and holds it shared.
pub(crate) fn hold(record: &Path) -> std::io::Result<File> {
    if let Some(parent) = record.parent() {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .append(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(record)?;
    file.lock_shared()?;
    Ok(file)
}

/// Adds `folders` (and files) to the record `held` (from [`hold`]), in
/// one write at its end, so holders adding at once keep each other's.
pub(crate) fn add(mut held: &File, folders: &[PathBuf]) -> std::io::Result<()> {
    let mut bytes = Vec::new();
    for folder in folders {
        bytes.extend_from_slice(folder.as_os_str().as_bytes());
        bytes.push(0);
    }
    held.write_all(&bytes)
}

/// Once the sandbox that held `held` has ended: if no other sandbox of the
/// work dir holds the record, removes the folders and files it lists
/// (only empty ones, never through a link) and empties it. Otherwise the last one
/// does.
pub(crate) fn clean(mut held: File) -> std::io::Result<()> {
    // Turns the shared lock into an exclusive one, or gives it up.
    if held.try_lock().is_err() {
        return Ok(());
    }
    let mut bytes = Vec::new();
    held.rewind()?;
    held.read_to_end(&mut bytes)?;
    // Deepest first: plans add in turn, so a folder can come before one
    // made inside it later, and only empty folders go.
    let mut paths: Vec<&Path> = bytes
        .split(|b| *b == 0)
        .filter(|f| !f.is_empty())
        .map(|p| Path::new(OsStr::from_bytes(p)))
        .collect();
    paths.sort_by_key(|p| std::cmp::Reverse(p.components().count()));
    for path in paths {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {
                let _ = fs::remove_dir(path);
            }
            Ok(meta) if meta.is_file() && meta.len() == 0 => {
                let _ = fs::remove_file(path);
            }
            _ => {}
        }
    }
    held.set_len(0)
}

/// How the sandbox made a path it binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Made {
    /// An empty folder; `recorded` when it goes once the last sandbox of
    /// the work dir has ended (an agent's, not a pod's).
    Folder { recorded: bool },
    /// An empty file, always recorded.
    File,
}

/// Makes again those of `made` that another sandbox's cleaner removed
/// before this session's cleaner held the record, and records them. Call
/// it only while the record is held, so nothing removes them again before
/// the session binds them. Never through a link: every folder on the way
/// must be a real one. A path that is now a link or of the other kind
/// refuses the session, as the plan would have; what was made before
/// that is recorded all the same.
pub(crate) fn remake(record: &Path, made: &[(PathBuf, Made)]) -> std::io::Result<()> {
    let mut ordered: Vec<&(PathBuf, Made)> = made.iter().collect();
    // Outermost first: the drafts folder's own folders are listed inside out.
    ordered.sort_by_key(|(path, _)| path.components().count());
    let mut again = Vec::new();
    let mut failed = Ok(());
    for (path, made) in ordered {
        match remake_one(path, *made != Made::File) {
            Ok(true) if *made != (Made::Folder { recorded: false }) => again.push(path.clone()),
            Ok(_) => {}
            Err(e) => {
                failed = Err(e);
                break;
            }
        }
    }
    // Inside out, as the cleaner removes only empty folders.
    again.reverse();
    if !again.is_empty() {
        add(&hold(record)?, &again)?;
    }
    failed
}

/// Makes `path` if missing; whether it did.
fn remake_one(path: &Path, folder: bool) -> std::io::Result<bool> {
    use rustix::fs::{AtFlags, FileType, Mode, OFlags};
    use std::path::Component;
    let refuse = |why: &str| std::io::Error::other(format!("{} {why}", path.display()));
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err(refuse("is no path the sandbox makes"));
    };
    let walk = OFlags::PATH | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let mut dir = rustix::fs::open("/", walk, Mode::empty())?;
    for part in parent.components() {
        match part {
            Component::RootDir => {}
            Component::Normal(part) => {
                dir = rustix::fs::openat(&dir, part, walk, Mode::empty())
                    .map_err(|e| refuse(&format!("has no real folder on its way: {e}")))?;
            }
            _ => return Err(refuse("is no path the sandbox makes")),
        }
    }
    let made = if folder {
        rustix::fs::mkdirat(&dir, name, Mode::from_raw_mode(0o777)).map(|()| true)
    } else {
        let create =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        rustix::fs::openat(&dir, name, create, Mode::from_raw_mode(0o666)).map(|_| true)
    };
    match made {
        Ok(made) => Ok(made),
        Err(rustix::io::Errno::EXIST) => {
            let stat = rustix::fs::statat(&dir, name, AtFlags::SYMLINK_NOFOLLOW)?;
            let kind = FileType::from_raw_mode(stat.st_mode);
            let wanted = if folder {
                FileType::Directory
            } else {
                FileType::RegularFile
            };
            if kind == wanted {
                Ok(false)
            } else {
                Err(refuse("is no longer what the sandbox made"))
            }
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn the_folders_go_only_when_the_last_holder_cleans() {
        let root = std::env::temp_dir().join(format!("ovra-made-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (vscode, idea) = (root.join("work/.vscode"), root.join("work/.idea"));
        fs::create_dir_all(&vscode).unwrap();
        fs::create_dir_all(&idea).unwrap();
        let record = record_of(&root.join("data"), "work");
        let first = hold(&record).unwrap();
        add(&first, std::slice::from_ref(&vscode)).unwrap();
        let second = hold(&record).unwrap();
        add(&second, std::slice::from_ref(&idea)).unwrap();
        clean(first).unwrap();
        assert!(vscode.is_dir() && idea.is_dir());
        clean(second).unwrap();
        assert!(!vscode.exists() && !idea.exists());
        // An empty file goes too; one written meanwhile stays.
        let (envrc, mcp) = (root.join("work/.envrc"), root.join("work/.mcp.json"));
        fs::write(&envrc, "").unwrap();
        fs::write(&mcp, "").unwrap();
        let third = hold(&record).unwrap();
        add(&third, &[envrc.clone(), mcp.clone()]).unwrap();
        fs::write(&mcp, "{}").unwrap();
        clean(third).unwrap();
        assert!(!envrc.exists() && mcp.exists());
        assert_eq!(fs::read(&record).unwrap(), b"");
        // A folder recorded before one made inside it later goes too.
        let (ovra, drafts) = (root.join("work/.ovra"), root.join("work/.ovra/extensions"));
        fs::create_dir_all(&drafts).unwrap();
        let fourth = hold(&record).unwrap();
        add(&fourth, std::slice::from_ref(&ovra)).unwrap();
        add(&fourth, std::slice::from_ref(&drafts)).unwrap();
        clean(fourth).unwrap();
        assert!(!ovra.exists());
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn what_another_cleaner_removed_is_made_again_and_recorded() {
        let root = std::env::temp_dir().join(format!("ovra-remake-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let work = root.join("work");
        fs::create_dir_all(&work).unwrap();
        let (ovra, drafts) = (work.join(".ovra"), work.join(".ovra/extensions"));
        let (claude, envrc) = (work.join(".claude"), work.join(".envrc"));
        fs::create_dir(&claude).unwrap();
        let record = record_of(&root.join("data"), "work");
        // Listed inside out, as the plan lists the drafts folder's own.
        let dir = Made::Folder { recorded: true };
        let made = [
            (drafts.clone(), dir),
            (ovra.clone(), dir),
            (claude.clone(), dir),
            (envrc.clone(), Made::File),
        ];
        let held = hold(&record).unwrap();
        remake(&record, &made).unwrap();
        assert!(drafts.is_dir() && claude.is_dir() && envrc.is_file());
        // `.claude` was there already: only what was made is recorded.
        // Inside out, so the cleaner empties `.ovra` before removing it.
        let listed: Vec<PathBuf> = fs::read(&record)
            .unwrap()
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| PathBuf::from(OsStr::from_bytes(p)))
            .collect();
        assert_eq!(listed, [drafts.clone(), envrc.clone(), ovra.clone()]);
        clean(held).unwrap();
        assert!(!ovra.exists() && !envrc.exists() && claude.is_dir());
        // A pod's folder is made but not recorded.
        let held = hold(&record).unwrap();
        remake(&record, &[(ovra.clone(), Made::Folder { recorded: false })]).unwrap();
        clean(held).unwrap();
        assert!(ovra.is_dir());
        fs::remove_dir(&ovra).unwrap();
        // A folder where a file was, a link where a folder was, or one on
        // the way refuses; what was made before is recorded still.
        fs::create_dir(&envrc).unwrap();
        assert!(remake(&record, &[(envrc.clone(), Made::File)]).is_err());
        fs::remove_dir(&claude).unwrap();
        std::os::unix::fs::symlink(&root, &claude).unwrap();
        let held = hold(&record).unwrap();
        assert!(remake(&record, &[(ovra.clone(), dir), (claude.clone(), dir)]).is_err());
        clean(held).unwrap();
        assert!(!ovra.exists());
        std::os::unix::fs::symlink(&root, &ovra).unwrap();
        assert!(remake(&record, &[(drafts.clone(), dir)]).is_err());
        assert!(!root.join("extensions").exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
