//! The folder in a project that holds its tasks' copies
//! (`docs/specs/copies-in-project.md`): `<root>/.ovra-copies`, kept out of
//! git through `.git/info/exclude` and, on macOS, out of Spotlight and
//! Time Machine.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use ovra_core::protected::COPIES_DIR;
use ovra_core::services::Result;

use crate::git::internal;

/// What `.git/info/exclude` gets, so the main checkout never lists copies.
const EXCLUDE_LINE: &str = "/.ovra-copies/";

/// Readies `<root>/.ovra-copies` and answers it; `None` where copies stay in
/// Ovra's data folder: a project in a folder a cloud service syncs, one
/// whose `.git` is not its own folder (a worktree or submodule itself), or
/// one where that name is taken by anything but a plain folder.
pub(crate) fn copies_dir(root: &Path) -> Result<Option<PathBuf>> {
    let git = root.join(".git");
    let own_git = fs::symlink_metadata(&git).is_ok_and(|m| m.is_dir());
    if synced(root) || !own_git {
        return Ok(None);
    }
    let dir = root.join(COPIES_DIR);
    match fs::symlink_metadata(&dir) {
        Ok(meta) if meta.is_dir() => {}
        // Never through a link someone put there.
        Ok(_) => return Ok(None),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            fs::create_dir(&dir).map_err(|e| failed(&dir, &e))?;
        }
        Err(e) => return Err(failed(&dir, &e)),
    }
    exclude(&git)?;
    marks(&dir);
    Ok(Some(dir))
}

/// Whether every part of `dir` below `root` that exists is a plain folder:
/// a copy is never made through a link someone put in the copies folder.
pub(crate) fn no_links_below(root: &Path, dir: &Path) -> bool {
    let Ok(rest) = dir.strip_prefix(root) else {
        return true;
    };
    let mut at = root.to_path_buf();
    rest.components().all(|part| {
        let Component::Normal(part) = part else {
            return false;
        };
        at.push(part);
        match fs::symlink_metadata(&at) {
            Ok(meta) => meta.is_dir(),
            Err(e) => e.kind() == ErrorKind::NotFound,
        }
    })
}

/// A project in iCloud Drive, Dropbox, OneDrive or Google Drive: syncing
/// gigabytes of builds is worse than keeping copies in Ovra's data folder.
fn synced(root: &Path) -> bool {
    let text = root.to_string_lossy().replace('\\', "/");
    text.contains("/Library/Mobile Documents/")
        || text.contains("/Library/CloudStorage/")
        || root.components().any(|c| {
            let name = c.as_os_str().to_string_lossy();
            name == "Dropbox" || name.starts_with("OneDrive") || name == "Google Drive"
        })
}

/// Adds [`EXCLUDE_LINE`] to the repository's own exclude file once.
fn exclude(git: &Path) -> Result<()> {
    let info = git.join("info");
    if !fs::symlink_metadata(&info).is_ok_and(|m| m.is_dir()) {
        fs::create_dir_all(&info).map_err(|e| failed(&info, &e))?;
    }
    let file = info.join("exclude");
    let text = match fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == ErrorKind::NotFound => String::new(),
        Err(e) => return Err(failed(&file, &e)),
    };
    if text.lines().any(|l| l.trim() == EXCLUDE_LINE) {
        return Ok(());
    }
    let mut text = text;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str("# Ovra's task copies (docs/specs/copies-in-project.md)\n");
    text.push_str(EXCLUDE_LINE);
    text.push('\n');
    fs::write(&file, text).map_err(|e| failed(&file, &e))
}

/// Keeps the folder out of Spotlight and Time Machine; best effort, and
/// never through a link put in its place.
#[cfg(target_os = "macos")]
fn marks(dir: &Path) {
    use rustix::fs::{Mode, OFlags};
    // What `tmutil addexclusion` sets: a binary plist of the string
    // "com.apple.backupd".
    const PLIST: &[u8] = b"bplist00_\x10\x11com.apple.backupd\x08\
        \x00\x00\x00\x00\x00\x00\x01\x01\
        \x00\x00\x00\x00\x00\x00\x00\x01\
        \x00\x00\x00\x00\x00\x00\x00\x00\
        \x00\x00\x00\x00\x00\x00\x00\x1c";
    let flags = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let _ = rustix::fs::open(
        dir.join(".metadata_never_index"),
        flags,
        Mode::from_raw_mode(0o644),
    );
    let _ = rustix::fs::lsetxattr(
        dir,
        "com.apple.metadata:com_apple_backup_excludeItem",
        PLIST,
        rustix::fs::XattrFlags::empty(),
    );
}

#[cfg(not(target_os = "macos"))]
fn marks(_dir: &Path) {}

fn failed(path: &Path, e: &std::io::Error) -> ovra_core::protocol::ProtocolError {
    internal(format!("cannot ready {}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    #[cfg(unix)]
    use super::no_links_below;
    use super::{EXCLUDE_LINE, copies_dir, synced};
    use crate::tests::{Repo, git, put};

    #[test]
    fn the_copies_folder_is_made_once_and_git_never_lists_it() {
        let repo = Repo::new(&[("a.txt", "a\n")]);
        let dir = copies_dir(&repo.root).unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(dir, Some(repo.root.join(".ovra-copies")));
        #[cfg(target_os = "macos")]
        assert!(
            repo.root
                .join(".ovra-copies/.metadata_never_index")
                .exists()
        );
        // Twice is fine and adds the line once.
        assert!(copies_dir(&repo.root).is_ok());
        let exclude = fs::read_to_string(repo.root.join(".git/info/exclude")).unwrap_or_default();
        assert_eq!(exclude.matches(EXCLUDE_LINE).count(), 1);
        put(&repo.root, ".ovra-copies/t1/a/x.txt", "x");
        assert_eq!(git(&repo.root, &["status", "--porcelain"]), "");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_in_its_place_or_below_it_is_never_followed() {
        let repo = Repo::new(&[("a.txt", "a\n")]);
        let outside = repo.tmp.path().join("outside");
        fs::create_dir_all(&outside).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&outside, repo.root.join(".ovra-copies"))
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(copies_dir(&repo.root).ok(), Some(None));

        fs::remove_file(repo.root.join(".ovra-copies")).unwrap_or_else(|e| panic!("{e}"));
        let dir = copies_dir(&repo.root).ok().flatten();
        let dir = dir.unwrap_or_else(|| panic!("no folder"));
        std::os::unix::fs::symlink(&outside, dir.join("t1")).unwrap_or_else(|e| panic!("{e}"));
        assert!(!no_links_below(&repo.root, &dir.join("t1/agent")));
        assert!(no_links_below(&repo.root, &dir.join("t2/agent")));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn a_copy_is_never_made_behind_a_link() {
        use ovra_core::services::Worktrees as _;
        let repo = Repo::new(&[("a.txt", "a\n")]);
        let w = crate::GitWorktrees::new();
        let dir = copies_dir(&repo.root).ok().flatten();
        let dir = dir.unwrap_or_else(|| panic!("no folder"));
        let outside = repo.tmp.path().join("outside");
        fs::create_dir_all(&outside).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&outside, dir.join("t1")).unwrap_or_else(|e| panic!("{e}"));
        let base = w.snapshot(repo.root.clone()).await;
        let base = base.unwrap_or_else(|e| panic!("{e:?}"));
        let made = w
            .create(
                repo.root.clone(),
                dir.join("t1/agent"),
                "ovra/t1/agent".into(),
                base,
            )
            .await;
        assert!(made.is_err());
        assert!(!outside.join("agent").exists());
    }

    #[test]
    fn synced_folders_keep_copies_in_the_data_folder() {
        let home = std::path::Path::new("/Users/a");
        assert!(synced(
            &home.join("Library/Mobile Documents/com~apple~CloudDocs/p")
        ));
        assert!(synced(&home.join("Dropbox/p")));
        assert!(synced(&home.join("Library/CloudStorage/GoogleDrive-a/p")));
        assert!(!synced(&home.join("Projects/p")));
    }

    #[test]
    fn a_worktree_or_submodule_keeps_copies_in_the_data_folder() {
        let repo = Repo::new(&[("a.txt", "a\n")]);
        let inner = repo.tmp.path().join("inner");
        fs::create_dir_all(&inner).unwrap_or_else(|e| panic!("{e}"));
        fs::write(inner.join(".git"), "gitdir: elsewhere\n").unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(copies_dir(&inner).ok(), Some(None));
    }
}
