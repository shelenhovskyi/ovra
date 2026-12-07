//! A new worktree's tracked files cloned from the main checkout
//! (`docs/specs/worktree-setup.md`, "Disk use"). Where the volume clones
//! (APFS, btrfs, XFS), every tracked file that is the same in the main
//! checkout as in the worktree's base is cloned from there, so it takes no
//! space until one side changes it, and git checks out only the rest. Git
//! itself decides what the worktree holds: it hashes each clone and writes
//! again every file that is not the base's, so a file an agent changed in
//! the main checkout meanwhile never reaches the copy.

use std::collections::HashSet;
use std::fs::File;
use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::path::Path;

use ovra_core::services::Result;
use rustix::fs::{FileType, Mode, OFlags, fstat, open, openat};

use crate::git::{self, Git};
use crate::include::{Clone, unix};

const PROBE: &str = ".ovra-clone-probe";

/// Whether git has `git hook run` (2.36 and later), which runs the
/// person's `post-checkout` after a checkout of Ovra's own; asked once.
fn runs_hooks() -> bool {
    static KNOWN: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KNOWN.get_or_init(|| {
        git::installed_version()
            .ok()
            .flatten()
            .is_some_and(|v| has_hook_command(&v))
    })
}

/// Whether git `version` (`2.39.3`) has `git hook run`.
fn has_hook_command(version: &str) -> bool {
    let mut parts = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let (major, minor) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    (major, minor) >= (2, 36)
}

/// Makes the empty folder `dir` and answers whether its tracked files can
/// be cloned: `clone` works in it, it is on the same volume as the main
/// checkout at `root`, and git can run the person's hook after.
pub(crate) fn prepare(root: &Path, dir: &Path, clone: Clone) -> Result<bool> {
    let made = |what: &str, e: std::io::Error| {
        git::internal(format!("cannot make {}: {what}: {e}", dir.display()))
    };
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(|e| made("its folder", e))?;
    }
    std::fs::create_dir(dir).map_err(|e| made("it", e))?;
    let device = |path: &Path| rustix::fs::stat(path).map(|s| s.st_dev).ok();
    if device(root).is_none() || device(root) != device(dir) {
        return Ok(false);
    }
    let probe = dir.join(PROBE);
    let works = (|| {
        let mut file = File::create_new(&probe)?;
        file.write_all(b"1")?;
        let to = open(
            dir,
            OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?;
        clone(
            &file,
            &to,
            &format!("{PROBE}-2"),
            Mode::from_raw_mode(0o600),
        )
        .map(drop)
    })()
    .is_ok();
    let _ = std::fs::remove_file(&probe);
    let _ = std::fs::remove_file(dir.join(format!("{PROBE}-2")));
    // Asked last: it starts git, which a volume that cannot clone never needs.
    Ok(works && runs_hooks())
}

/// Fills the worktree `dir`, made with `git worktree add --no-checkout` at
/// `base`, from the main checkout at `root`: clones first (only a help: a
/// failure leaves every file to git), then `git checkout -f`, which writes
/// what is missing or not the base's. No hook runs: [`post_checkout`] runs
/// the person's as `git worktree add` would.
pub(crate) fn fill(root: &Path, dir: &Path, base: &str, clone: Clone) -> Result<()> {
    let cloned = clone_same(root, dir, base, clone).unwrap_or(0);
    // Every entry's stat is checked, whatever the person's config says.
    let git = |sub: &str| {
        Git::without_hooks(dir, sub)
            .env("GIT_CONFIG_COUNT", "1")
            .env("GIT_CONFIG_KEY_0", "core.ignoreStat")
            .env("GIT_CONFIG_VALUE_0", "false")
    };
    git("read-tree").arg("HEAD").run()?;
    if cloned > 0 {
        // Hashes each clone once and records its stat, so the checkout
        // leaves the ones that match alone; exits 1 when some do not.
        git("update-index").args(["-q", "--refresh"]).output()?;
    }
    git("checkout").args(["-f", "-q"]).run()?;
    Ok(())
}

/// The person's `post-checkout` hook in the new worktree `dir` at `base`,
/// with the arguments `git worktree add` gives it (no earlier commit).
pub(crate) fn post_checkout(dir: &Path, base: &str) -> Result<()> {
    let none = "0".repeat(base.len());
    Git::with_hooks(dir, "hook")
        .args(["run", "--ignore-missing", "post-checkout", "--"])
        .args([none.as_str(), base, "1"])
        .run()
        .map(drop)
}

/// Clones each regular tracked file of `base` that the main checkout still
/// holds unchanged into `dir`; answers how many were cloned. A file that
/// cannot be cloned is left to the checkout.
fn clone_same(root: &Path, dir: &Path, base: &str, clone: Clone) -> Result<usize> {
    let changed: HashSet<String> = git::fields(
        &Git::new(root, "diff")
            .args([
                "-z",
                "--name-only",
                "--no-renames",
                "--no-ext-diff",
                base,
                "--",
            ])
            .run()?,
    )
    .collect();
    let listing = Git::new(root, "ls-tree")
        .args(["-r", "-z", "--full-tree", base])
        .run()?;
    let folder = |path: &Path| {
        open(
            path,
            OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|e| git::internal(format!("cannot open {}: {e}", path.display())))
    };
    let (from, to) = (folder(root)?, folder(dir)?);
    let mut cloned = 0;
    for entry in git::fields(&listing) {
        // `<mode> blob <id>\t<path>`; links and submodules are git's.
        let Some((head, path)) = entry.split_once('\t') else {
            continue;
        };
        let mode = match head.split(' ').next() {
            Some("100644") => 0o644,
            Some("100755") => 0o755,
            _ => continue,
        };
        if changed.contains(path) {
            continue;
        }
        if one(&from, &to, path, Mode::from_raw_mode(mode), clone).is_ok() {
            cloned += 1;
        }
    }
    Ok(cloned)
}

/// Clones the file at `path` below `from` to the same place below `to`,
/// never through a link on either side, and only a regular file.
fn one(from: &OwnedFd, to: &OwnedFd, path: &str, mode: Mode, clone: Clone) -> std::io::Result<()> {
    // Only plain names: a tree an agent wrote may hold `..`.
    let odd = |p: &str| p.is_empty() || p == "." || p == ".." || p.eq_ignore_ascii_case(".git");
    if path.split('/').any(odd) {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    let (from, name) = unix::parent(from, path, false)?;
    let (to, _) = unix::parent(to, path, true)?;
    let source = openat(&from, name, unix::SOURCE, Mode::empty())?;
    if FileType::from_raw_mode(fstat(&source)?.st_mode) != FileType::RegularFile {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    clone(&File::from(source), &to, name, mode).map(drop)
}

#[cfg(test)]
mod tests {
    use std::fs::{self, File};
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    use rustix::fs::Mode;

    use crate::tests::{Repo, git, put, read};

    /// Long ago: a file that still has this time was never written again.
    const OLD: Duration = Duration::from_secs(1_000_000_000);

    /// Stands in for a volume that clones: a copy dated [`OLD`], except
    /// `racy.txt`, which "changed while it was cloned".
    fn fake_clone(from: &File, to: &OwnedFd, name: &str, mode: Mode) -> io::Result<File> {
        let target = File::from(rustix::fs::openat(
            to,
            name,
            crate::include::unix::TARGET,
            mode,
        )?);
        if name == "racy.txt" {
            io::Write::write_all(&mut &target, b"half written\n")?;
        } else {
            io::copy(&mut &*from, &mut &target)?;
        }
        target.set_modified(SystemTime::UNIX_EPOCH + OLD)?;
        Ok(target)
    }

    fn never(_: &File, _: &OwnedFd, _: &str, _: Mode) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn untouched(dir: &Path, path: &str) -> bool {
        fs::symlink_metadata(dir.join(path))
            .and_then(|m| m.modified())
            .is_ok_and(|t| t == SystemTime::UNIX_EPOCH + OLD)
    }

    #[test]
    fn files_the_same_as_the_base_are_cloned_and_the_rest_checked_out() {
        let repo = Repo::new(&[
            ("a.txt", "a\n"),
            ("deep/b.txt", "b\n"),
            ("run.sh", "#!/bin/sh\n"),
            ("racy.txt", "racy\n"),
            ("edited.txt", "committed\n"),
        ]);
        let root = &repo.root;
        fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o755))
            .unwrap_or_else(|e| panic!("{e}"));
        symlink("a.txt", root.join("link")).unwrap_or_else(|e| panic!("{e}"));
        git(root, &["add", "--all"]);
        git(root, &["commit", "--quiet", "-m", "more"]);
        put(root, "edited.txt", "not committed\n");
        let dir = repo.worktree_dir();

        let info = crate::create_with(root, &dir, "ovra/t1", "HEAD", fake_clone)
            .unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(git(&dir, &["status", "--porcelain"]), "");
        assert_eq!(git(&dir, &["rev-parse", "HEAD"]).trim(), info.base);
        for (path, text) in [
            ("a.txt", "a\n"),
            ("deep/b.txt", "b\n"),
            ("racy.txt", "racy\n"),
            ("edited.txt", "committed\n"),
        ] {
            assert_eq!(read(&dir, path).as_deref(), Some(text), "{path}");
        }
        // Clones git found right stay as they are; the rest it wrote.
        assert!(untouched(&dir, "a.txt"));
        assert!(untouched(&dir, "deep/b.txt"));
        assert!(untouched(&dir, "run.sh"));
        assert!(!untouched(&dir, "racy.txt"));
        assert!(!untouched(&dir, "edited.txt"));
        let mode = fs::metadata(dir.join("run.sh")).map(|m| m.mode() & 0o777);
        assert_eq!(mode.ok(), Some(0o755));
        assert_eq!(fs::read_link(dir.join("link")).ok(), Some("a.txt".into()));
        assert!(!dir.join(super::PROBE).exists());
    }

    #[test]
    fn a_link_in_the_main_checkout_is_never_followed() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (root, dir, outside) = (
            tmp.path().join("r"),
            tmp.path().join("w"),
            tmp.path().join("o"),
        );
        put(&outside, "secret.txt", "outside\n");
        put(&root, "top.txt", "top\n");
        // An agent swapped a tracked folder and a file for links.
        symlink(&outside, root.join("sub")).unwrap_or_else(|e| panic!("{e}"));
        symlink(outside.join("secret.txt"), root.join("file.txt"))
            .unwrap_or_else(|e| panic!("{e}"));
        fs::create_dir(&dir).unwrap_or_else(|e| panic!("{e}"));
        let open = |p: &Path| {
            let flags = rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::CLOEXEC;
            rustix::fs::open(p, flags, Mode::empty()).unwrap_or_else(|e| panic!("{e}"))
        };
        let (from, to) = (open(&root), open(&dir));
        let mode = Mode::from_raw_mode(0o644);

        assert!(super::one(&from, &to, "sub/secret.txt", mode, fake_clone).is_err());
        assert!(super::one(&from, &to, "file.txt", mode, fake_clone).is_err());
        put(tmp.path(), "above.txt", "above\n");
        for odd in [
            "../above.txt",
            "./top.txt",
            "a//top.txt",
            ".git/config",
            "sub/../top.txt",
        ] {
            assert!(
                super::one(&from, &to, odd, mode, fake_clone).is_err(),
                "{odd}"
            );
        }
        assert_eq!(read(tmp.path(), "above.txt").as_deref(), Some("above\n"));
        assert_eq!(fs::read_dir(&dir).map(Iterator::count).ok(), Some(0));
        assert!(super::one(&from, &to, "top.txt", mode, fake_clone).is_ok());
        assert!(!dir.join("file.txt").exists());
        assert!(!dir.join("sub/secret.txt").exists());
        assert_eq!(read(&dir, "top.txt").as_deref(), Some("top\n"));
    }

    #[test]
    fn git_before_2_36_checks_out_as_before() {
        assert!(super::has_hook_command("2.36.0"));
        assert!(super::has_hook_command("2.39.3"));
        assert!(super::has_hook_command("2.45.2.windows.1"));
        assert!(super::has_hook_command("3.0"));
        assert!(!super::has_hook_command("2.34.1"));
        assert!(!super::has_hook_command("2.30"));
        assert!(!super::has_hook_command("odd"));
    }

    /// The person's `post-checkout` runs once, as after `git worktree add`;
    /// when it fails the worktree stays, as git leaves it.
    #[test]
    fn the_post_checkout_hook_runs_as_after_a_plain_add() {
        let repo = Repo::new(&[("a.txt", "a\n")]);
        let hooks = repo.tmp.path().join("hooks");
        let log = repo.tmp.path().join("hook.log");
        let script = format!("#!/bin/sh\necho \"$@\" >> '{}'\nexit 1\n", log.display());
        put(&hooks, "post-checkout", &script);
        fs::set_permissions(
            hooks.join("post-checkout"),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap_or_else(|e| panic!("{e}"));
        git(
            &repo.root,
            &["config", "core.hooksPath", &hooks.to_string_lossy()],
        );
        let dir = repo.worktree_dir();

        let made = crate::create_with(&repo.root, &dir, "ovra/t1", "HEAD", fake_clone);

        assert!(made.is_err());
        let head = git(&repo.root, &["rev-parse", "HEAD"]);
        let zero = "0".repeat(head.trim().len());
        assert_eq!(
            fs::read_to_string(&log).ok(),
            Some(format!("{zero} {} 1\n", head.trim()))
        );
        assert_eq!(read(&dir, "a.txt").as_deref(), Some("a\n"));
        assert!(untouched(&dir, "a.txt"));
    }

    #[test]
    fn without_cloning_the_worktree_is_checked_out_as_before() {
        let repo = Repo::new(&[("a.txt", "a\n")]);
        let dir = repo.worktree_dir();
        assert!(super::prepare(&repo.root, &dir, never).is_ok_and(|works| !works));
        fs::remove_dir(&dir).unwrap_or_else(|e| panic!("{e}"));

        crate::create_with(&repo.root, &dir, "ovra/t1", "HEAD", never)
            .unwrap_or_else(|e| panic!("{e:?}"));

        assert_eq!(read(&dir, "a.txt").as_deref(), Some("a\n"));
        assert_eq!(git(&dir, &["status", "--porcelain"]), "");
    }
}
