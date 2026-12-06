//! The size of a worktree on disk (`docs/specs/worktree-setup.md`, "Disk
//! use").

use std::fs::{self, Metadata};
use std::path::Path;
use std::time::{Duration, Instant};

use ovra_core::protocol::orchestration::DiskUsage;
#[cfg(unix)]
use ovra_core::services::Result;

/// Adds up what the files under `dir` take on disk, never following a
/// link, for at most `budget`. Where the volume says what each file shares
/// with no other, only that counts and the size is `exact`: what removing
/// `dir` frees. Elsewhere cloned blocks count in full, so a complete count
/// is an upper bound; one cut short is a lower bound.
pub(crate) fn usage(dir: &Path, budget: Duration) -> DiskUsage {
    let started = Instant::now();
    let mut usage = DiskUsage {
        bytes: 0,
        complete: true,
        exact: true,
    };
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        if started.elapsed() >= budget {
            usage.complete = false;
            break;
        }
        // A folder that went or cannot be read counts as empty.
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            // A hard link's blocks stay while another name holds them
            // (pnpm's `node_modules`), so they are not the folder's own.
            let private = (meta.is_file() && links(&meta) == 1)
                .then(|| crate::private::private_bytes(&entry.path()))
                .flatten();
            usage.exact &= private.is_some() || !meta.is_file();
            usage.bytes += private.unwrap_or_else(|| on_disk(&meta));
            if meta.is_dir() {
                folders.push(entry.path());
            }
        }
    }
    usage
}

/// Bytes an unprivileged process may still write on the volume that holds
/// `dir`: the blocks free for non-root users (`f_bavail`), not the ones
/// kept for root.
#[cfg(unix)]
pub(crate) fn free_space(dir: &Path) -> Result<u64> {
    let stat = rustix::fs::statvfs(dir).map_err(|e| {
        crate::git::internal(format!("cannot ask {} for free space: {e}", dir.display()))
    })?;
    Ok(stat.f_bavail.saturating_mul(stat.f_frsize))
}

#[cfg(unix)]
fn on_disk(meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    meta.blocks() * 512
}

#[cfg(not(unix))]
fn on_disk(meta: &Metadata) -> u64 {
    meta.len()
}

#[cfg(unix)]
fn links(meta: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt as _;
    meta.nlink()
}

#[cfg(not(unix))]
fn links(_: &Metadata) -> u64 {
    1
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::usage;
    use crate::tests::put;

    #[test]
    fn the_size_counts_every_file_until_the_time_is_up() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = tmp.path();
        put(dir, "a.bin", &"a".repeat(10_000));
        put(dir, "deep/er/b.bin", &"b".repeat(20_000));
        #[cfg(unix)]
        std::os::unix::fs::symlink("/usr", dir.join("link")).unwrap_or_else(|e| panic!("{e}"));

        let full = usage(dir, Duration::from_secs(2));
        assert!(full.complete);
        // At least the bytes written; a link to a big folder adds next to
        // nothing.
        assert!((30_000..1 << 20).contains(&full.bytes), "{full:?}");

        let cut = usage(dir, Duration::ZERO);
        assert!(!cut.complete);
        assert!(cut.bytes < full.bytes);
    }

    /// Exact where the volume tells each file's own bytes; a hard link's
    /// blocks are shared with its other name, so never.
    #[cfg(unix)]
    #[test]
    fn the_size_is_exact_only_when_every_files_own_bytes_are_known() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let dir = tmp.path();
        put(dir, "a.bin", &"a".repeat(10_000));
        let known = crate::private::private_bytes(&dir.join("a.bin")).is_some();
        assert_eq!(usage(dir, Duration::from_secs(2)).exact, known);

        std::fs::hard_link(dir.join("a.bin"), dir.join("b.bin")).unwrap_or_else(|e| panic!("{e}"));
        assert!(!usage(dir, Duration::from_secs(2)).exact);
    }

    #[cfg(unix)]
    #[test]
    fn free_space_is_known_for_a_folder_and_an_error_for_none() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let free = super::free_space(tmp.path()).unwrap_or_else(|e| panic!("{e}"));
        assert!(free > 0);
        let missing = super::free_space(&tmp.path().join("gone"));
        assert!(missing.is_err());
    }
}
