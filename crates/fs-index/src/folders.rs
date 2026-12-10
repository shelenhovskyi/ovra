//! `projects.folders`: the folders a person can pick as a project where the
//! window has no system folder dialog.

use std::path::{Path, PathBuf};
use std::{fs, io};

use ovra_services::protocol::projects::{Folder, FolderListing};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{RealPath, Result};

use crate::resolve::io_error;

/// Lists the folders in `path`, or in the home folder when it is `None`.
/// Hidden folders and names that are not UTF-8 are left out. Every entry is
/// looked at (folder? repository?) before the cap applies.
pub(crate) fn list(path: Option<PathBuf>) -> Result<FolderListing> {
    let path = match path {
        Some(path) => path,
        None => std::env::home_dir()
            .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "no home folder"))?,
    };
    let path = plain(fs::canonicalize(&path).map_err(|e| error(&path, &e))?);
    let mut folders: Vec<Folder> = fs::read_dir(&path)
        .map_err(|e| error(&path, &e))?
        .filter_map(std::result::Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let dir = entry.path();
            // Follows links: a link to a folder is a folder to open.
            (!name.starts_with('.') && dir.is_dir()).then(|| Folder {
                git: dir.join(".git").exists(),
                name,
            })
        })
        .collect();
    folders.sort_by_cached_key(|f| (f.name.to_lowercase(), f.name.clone()));
    let truncated = folders.len() > FolderListing::MAX;
    folders.truncate(FolderListing::MAX);
    Ok(FolderListing {
        parent: path.parent().map(|p| p.display().to_string()),
        path: path.display().to_string(),
        folders,
        truncated,
    })
}

/// Makes the empty folder `name` in the existing folder `parent` (never its
/// parents: a mistyped location fails instead of growing folders), and
/// answers its full, canonical path.
pub(crate) fn create(parent: &Path, name: &str) -> Result<PathBuf> {
    let parent = plain(fs::canonicalize(parent).map_err(|e| error(parent, &e))?);
    if !parent.is_dir() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{} is not a folder", parent.display()),
        ));
    }
    let path = parent.join(name);
    match fs::create_dir(&path) {
        Ok(()) => Ok(path),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("{} already exists", path.display()),
        )),
        Err(e) => Err(error(&path, &e)),
    }
}

/// Where `path` leads (`~/` is the home folder), followed through every
/// link, and whether a folder is there.
pub(crate) fn real(path: &str) -> Result<RealPath> {
    let given = match path.strip_prefix("~/") {
        Some(rest) => std::env::home_dir()
            .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "no home folder"))?
            .join(rest),
        None => PathBuf::from(path),
    };
    let real = plain(fs::canonicalize(&given).map_err(|e| error(&given, &e))?);
    let (folder, file) = (real.is_dir(), real.is_file());
    Ok(RealPath {
        path: real,
        folder,
        file,
    })
}

/// A folder the person may not read is theirs to fix, not an internal error.
fn error(path: &Path, err: &io::Error) -> ProtocolError {
    if err.kind() == io::ErrorKind::PermissionDenied {
        ProtocolError::new(ErrorCode::Forbidden, format!("{}: {err}", path.display()))
    } else {
        io_error(path.display(), err)
    }
}

/// Drops Windows' `\\?\` prefix from a canonical path that does not need it.
fn plain(path: PathBuf) -> PathBuf {
    match path.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => Path::new(rest).to_path_buf(),
        _ => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_real_path_follows_every_link_and_says_whether_it_is_a_folder() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let base = plain(fs::canonicalize(tmp.path()).expect("canonical"));
        fs::create_dir(base.join("keys")).expect("dir");
        fs::write(base.join("keys/id"), "k").expect("file");
        std::os::unix::fs::symlink(base.join("keys/id"), base.join("notes.md")).expect("link");
        let file = real(&base.join("notes.md").display().to_string()).expect("real");
        assert_eq!(
            (file.path, file.folder, file.file),
            (base.join("keys/id"), false, true)
        );
        let folder = real(&base.join("keys").display().to_string()).expect("real");
        assert!(folder.folder);
        assert!(!real("/dev/null").expect("real").file);
        let missing = real(&base.join("gone").display().to_string()).err();
        assert_eq!(missing.map(|e| e.code), Some(ErrorCode::NotFound));
    }

    #[test]
    fn creates_one_new_folder_and_refuses_a_taken_name_or_a_missing_parent() {
        let tmp = tempfile::tempdir().expect("temp dir");
        let made = create(tmp.path(), "Book club").expect("created");
        assert!(made.is_dir());
        assert_eq!(made.file_name().and_then(|n| n.to_str()), Some("Book club"));
        let again = create(tmp.path(), "Book club").expect_err("taken");
        assert_eq!(again.code, ErrorCode::Conflict);
        assert!(create(&tmp.path().join("missing"), "a").is_err());
        assert!(!tmp.path().join("missing").exists());
    }

    #[test]
    fn lists_visible_folders_sorted_and_marks_repositories() {
        let tmp = tempfile::tempdir().expect("temp dir");
        for dir in ["beta", "Alpha/.git", ".hidden", "gamma"] {
            fs::create_dir_all(tmp.path().join(dir)).expect("mkdir");
        }
        fs::write(tmp.path().join("file.txt"), "").expect("write");
        let listing = list(Some(tmp.path().to_path_buf())).expect("listed");
        let names: Vec<_> = listing
            .folders
            .iter()
            .map(|f| (f.name.as_str(), f.git))
            .collect();
        assert_eq!(names, [("Alpha", true), ("beta", false), ("gamma", false)]);
        let canonical = plain(fs::canonicalize(tmp.path()).expect("canonical"));
        assert_eq!(listing.path, canonical.display().to_string());
        assert_eq!(
            listing.parent,
            canonical.parent().map(|p| p.display().to_string())
        );
        assert!(!listing.truncated);
    }

    #[test]
    fn an_unreadable_folder_is_forbidden() {
        let err = error(
            Path::new("/root"),
            &io::Error::from(io::ErrorKind::PermissionDenied),
        );
        assert_eq!(err.code, ErrorCode::Forbidden);
        assert!(err.message.starts_with("/root: "), "{}", err.message);
    }

    #[test]
    fn a_missing_folder_or_a_file_is_not_found() {
        let tmp = tempfile::tempdir().expect("temp dir");
        fs::write(tmp.path().join("file.txt"), "").expect("write");
        for path in ["missing", "file.txt"] {
            let err = list(Some(tmp.path().join(path))).expect_err("not listed");
            assert_eq!(err.code, ErrorCode::NotFound, "{path}");
        }
    }
}
