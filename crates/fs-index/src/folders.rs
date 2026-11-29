//! `projects.folders`: the folders a person can pick as a project where the
//! window has no system folder dialog.

use std::path::{Path, PathBuf};
use std::{fs, io};

use ovra_core::protocol::projects::{Folder, FolderListing};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::Result;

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
        let canonical = fs::canonicalize(tmp.path()).expect("canonical");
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
