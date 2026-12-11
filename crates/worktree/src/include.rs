//! Copying the ignored files `.worktreeinclude` lists from the main checkout
//! into a new worktree (`docs/specs/worktree-setup.md`).
//!
//! Every folder on the way is opened without following links, on both
//! sides: an agent in the main checkout may swap a folder for a link at any
//! moment, and Ovra must neither read nor write through one.

#[cfg(unix)]
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{self, Read as _, Seek as _};
#[cfg(unix)]
use std::os::fd::OwnedFd;
use std::path::Path;

use ovra_services::{Included, Result, SkippedInclude};
#[cfg(unix)]
use rustix::fs::Mode;
use sha2::{Digest as _, Sha256};

#[cfg(unix)]
use crate::git::{self, Git};

const LIST: &str = ".worktreeinclude";

/// Folders cloned into a new worktree when the project has no
/// `.worktreeinclude`, so a copy starts warm: dependencies and build
/// output, never hand-made files. Only ever cloned, and skipped without a
/// word where the volume cannot clone.
#[cfg(unix)]
const WARM: &str = "node_modules/\ntarget/\n.build/\nPods/\n";

/// The most bytes plain (not cloned) copies may take in all.
#[cfg(unix)]
const PLAIN_CAP: u64 = 256 << 20;

#[cfg(unix)]
const SYMLINK: &str = "a symlink";
#[cfg(unix)]
const NO_CLONE: &str = "a folder, and this volume cannot clone";

pub(crate) fn include(root: &Path, dir: &Path) -> Result<Included> {
    #[cfg(unix)]
    return copy_in(root, dir, PLAIN_CAP, clone);
    #[cfg(not(unix))]
    copy_in(root, dir)
}

/// Names `file`'s content: the hex SHA-256 of what it holds, read from the
/// start.
pub(crate) fn hash(file: &mut File) -> io::Result<String> {
    file.rewind()?;
    let mut hasher = Sha256::new();
    let mut chunk = vec![0; 64 * 1024];
    loop {
        match file.read(&mut chunk)? {
            0 => break,
            n => hasher.update(&chunk[..n]),
        }
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

/// A copy-on-write clone of `from` as the new file `name` in the folder
/// `to`, with `mode`, opened at least for reading; nothing it made is left
/// behind when it fails. `AlreadyExists` when `name` is taken.
#[cfg(unix)]
pub(crate) type Clone = fn(&File, &OwnedFd, &str, Mode) -> io::Result<File>;

#[cfg(target_os = "linux")]
pub(crate) fn clone(from: &File, to: &OwnedFd, name: &str, mode: Mode) -> io::Result<File> {
    use rustix::fs::{AtFlags, openat, unlinkat};
    let target = File::from(openat(to, name, unix::TARGET, mode)?);
    match rustix::fs::ioctl_ficlone(&target, from) {
        Ok(()) => Ok(target),
        Err(e) => {
            let _ = unlinkat(to, name, AtFlags::empty());
            Err(e.into())
        }
    }
}

/// `clonefile(2)` on APFS. It makes the file itself (it cannot clone into
/// one that exists) with `from`'s mode, which is then set to `mode` (the
/// source's permission bits: no umask, the worktree is private anyway).
/// Opened read-only: a read-only source makes a read-only clone, and
/// nothing writes to it.
#[cfg(target_os = "macos")]
pub(crate) fn clone(from: &File, to: &OwnedFd, name: &str, mode: Mode) -> io::Result<File> {
    use rustix::fs::{AtFlags, CloneFlags, FileType, OFlags, chmodat, fclonefileat, fstat};
    use rustix::fs::{openat, unlinkat};
    // Owned by Ovra's user, as a plain copy would be.
    fclonefileat(from, to, name, CloneFlags::NOOWNERCOPY)?;
    let opened = chmodat(to, name, mode, AtFlags::SYMLINK_NOFOLLOW).and_then(|()| {
        openat(
            to,
            name,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )
    });
    let fd = match opened {
        Ok(fd) => fd,
        Err(e) => {
            let _ = unlinkat(to, name, AtFlags::empty());
            return Err(e.into());
        }
    };
    // Still the clone: nothing put another file at `name` meanwhile. Left
    // alone otherwise, as it is not Ovra's.
    let stat = fstat(&fd)?;
    if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile || stat.st_nlink != 1 {
        return Err(io::Error::other("replaced while it was cloned"));
    }
    Ok(File::from(fd))
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
pub(crate) fn clone(_: &File, _: &OwnedFd, _: &str, _: Mode) -> io::Result<File> {
    Err(io::ErrorKind::Unsupported.into())
}

/// The paths to copy: matched by `list` (the lines of `.worktreeinclude`)
/// and ignored by git. Folders a folder line matched end in `/`.
#[cfg(unix)]
fn listed(root: &Path, list: &str) -> Result<Vec<String>> {
    // Patterns as git reads them from a file: no blank lines or comments,
    // trailing spaces dropped unless escaped.
    let lines: Vec<&str> = list
        .lines()
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .map(|l| match l.trim_end_matches(' ') {
            t if t.ends_with('\\') && t.len() < l.len() => &l[..=t.len()],
            t => t,
        })
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    // Untracked paths `lines` match; with `-x` alone git's own rules do not
    // count. `--directory` names a folder whose every path matches once
    // instead of file by file.
    let matching = |lines: &[&str], whole: bool, under: Option<&str>| -> Result<Vec<String>> {
        let mut git = Git::new(root, "ls-files").args(["-z", "--others", "--ignored"]);
        for line in lines {
            git = git.arg(format!("--exclude={line}"));
        }
        if whole {
            git = git.args(["--directory", "--no-empty-directory"]);
        }
        if let Some(under) = under {
            git = git.args(["--", under]);
        }
        Ok(git::fields(&git.run()?).collect())
    };
    if lines.is_empty() {
        return Ok(Vec::new());
    }
    let list = &lines[..];
    let folder_lines: Vec<&str> = lines.iter().copied().filter(|l| l.ends_with('/')).collect();
    let folders = match folder_lines.is_empty() {
        true => Vec::new(),
        false => matching(&folder_lines, true, None)?,
    };
    let in_folder = |p: &str| folders.iter().any(|f| p.starts_with(f.as_str()));
    let mut paths = folders.clone();
    for path in matching(list, true, None)? {
        if path.ends_with('/') && !in_folder(&path) {
            // Every path in it matched a file line (`sub/.env` alone in `sub`).
            let files = matching(list, false, Some(&path))?;
            paths.extend(files.into_iter().filter(|f| !in_folder(f)));
        } else if !in_folder(&path) {
            paths.push(path);
        }
    }
    let out = Git::new(root, "ls-files")
        .args(["-z", "--others", "--ignored", "--exclude-standard"])
        .args(["--directory", "--no-empty-directory"])
        .run()?;
    let ignored: BTreeSet<String> = git::fields(&out).collect();
    let is_ignored = |path: &str| {
        ignored.contains(path)
            || path
                .match_indices('/')
                .any(|(end, _)| ignored.contains(&path[..=end]))
    };
    let mut picked = BTreeSet::new();
    for path in paths {
        if is_ignored(&path) {
            picked.insert(path);
        } else if path.ends_with('/') {
            // A folder git ignores only part of (`config/` with an ignored
            // `.env` beside tracked files): those parts.
            picked.extend(ignored.iter().filter(|i| i.starts_with(&path)).cloned());
        }
    }
    // Sorted, a folder comes right before what is in it.
    let mut kept: Vec<String> = Vec::new();
    for path in picked {
        if !kept
            .last()
            .is_some_and(|k| k.ends_with('/') && path.starts_with(k))
        {
            kept.push(path);
        }
    }
    Ok(kept)
}

#[cfg(not(unix))]
fn copy_in(root: &Path, _: &Path) -> Result<Included> {
    let mut included = Included::default();
    if std::fs::symlink_metadata(root.join(LIST)).is_ok() {
        let reason = "copying it is not available on this system yet";
        included.skipped.push(skip(LIST, reason));
    }
    Ok(included)
}

#[cfg(unix)]
fn copy_in(root: &Path, dir: &Path, cap: u64, clone: Clone) -> Result<Included> {
    use rustix::fs::{Mode, OFlags, open, openat};
    use rustix::io::Errno;
    let mut included = Included::default();
    let top = |path: &Path| {
        open(path, OFlags::DIRECTORY | OFlags::CLOEXEC, Mode::empty())
            .map_err(|e| git::internal(format!("cannot open {}: {e}", path.display())))
    };
    let from = top(root)?;
    let (list, warm) = match openat(&from, LIST, unix::SOURCE, Mode::empty()) {
        Ok(fd) => (io::read_to_string(File::from(fd)), false),
        Err(Errno::NOENT) => (Ok(WARM.to_owned()), true),
        Err(Errno::LOOP) => {
            included.skipped.push(skip(LIST, SYMLINK));
            return Ok(included);
        }
        Err(e) => (Err(e.into()), false),
    };
    let list = list.map_err(|e| git::internal(format!("cannot read {LIST}: {e}")))?;
    let mut paths = listed(root, &list)?;
    if warm {
        // Whole folders only: the ignored parts of a folder git does not
        // ignore as a whole may be hand-made.
        paths.retain(|p| p.ends_with('/'));
    }
    let mut copy = unix::Copy {
        from,
        to: top(dir)?,
        dir,
        cap,
        plain: 0,
        cloned: 0,
        clone,
        can_clone: None,
        out: &mut included,
    };
    for path in &paths {
        if path
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(".git"))
        {
            copy.out.skipped.push(skip(path, "under .git"));
        } else if let Some(folder) = path.strip_suffix('/') {
            copy.folder(folder);
        } else {
            copy.file(path);
        }
    }
    if warm {
        // The person named nothing, so nothing left out is news to them,
        // and what went in is Ovra's warm start, not theirs: whole ignored
        // folders, build output to `drop_built` and to removal like any.
        included = Included::default();
    } else {
        // A list that names only `.env`, as Claude Code's users write it,
        // must not turn the warm start off without a word: the warm
        // folders are cloned too, quietly, unless the list reached into
        // one of them (it then decides what of it comes).
        let warm: Vec<String> = listed(root, WARM)?
            .into_iter()
            .filter(|p| p.ends_with('/'))
            .filter(|w| {
                !paths
                    .iter()
                    .any(|p| p.starts_with(w.as_str()) || w.starts_with(p.as_str()))
            })
            .collect();
        let mut quiet = Included::default();
        let mut copy = unix::Copy {
            from: top(root)?,
            to: top(dir)?,
            dir,
            cap: 0,
            plain: 0,
            cloned: 0,
            clone,
            can_clone: None,
            out: &mut quiet,
        };
        for folder in &warm {
            let folder = folder.trim_end_matches('/');
            if !folder
                .split('/')
                .any(|part| part.eq_ignore_ascii_case(".git"))
            {
                copy.folder(folder);
            }
        }
        // Not the person's, like the warm start without a list: nothing
        // of it is reported.
        drop(quiet);
    }
    Ok(included)
}

fn skip(path: &str, reason: &str) -> SkippedInclude {
    SkippedInclude {
        path: path.to_owned(),
        reason: reason.to_owned(),
    }
}

#[cfg(unix)]
pub(crate) mod unix {
    use std::fs::File;
    use std::io;
    use std::os::fd::OwnedFd;
    use std::path::Path;

    use ovra_services::{Included, IncludedFile};
    use rustix::fs::{
        AtFlags, Dir, FileType, Mode, OFlags, fstat, mkdirat, openat, readlinkat, symlinkat,
        unlinkat,
    };
    use rustix::io::Errno;

    use super::{Clone, NO_CLONE, SYMLINK, hash, skip};

    const FOLDER: OFlags = OFlags::DIRECTORY
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC)
        .union(OFlags::RDONLY);
    /// Never blocks on a FIFO; only regular files are read.
    pub(crate) const SOURCE: OFlags = OFlags::RDONLY
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC)
        .union(OFlags::NONBLOCK);
    pub(crate) const TARGET: OFlags = OFlags::RDWR
        .union(OFlags::CREATE)
        .union(OFlags::EXCL)
        .union(OFlags::NOFOLLOW)
        .union(OFlags::CLOEXEC);

    /// One run of [`super::copy_in`].
    pub(super) struct Copy<'a> {
        pub(super) from: OwnedFd,
        pub(super) to: OwnedFd,
        /// The worktree `to` is open at, made by Ovra just now.
        pub(super) dir: &'a Path,
        pub(super) cap: u64,
        /// Bytes copied plainly so far.
        pub(super) plain: u64,
        /// Bytes cloned into the folder being cloned so far.
        pub(super) cloned: u64,
        pub(super) clone: Clone,
        /// Learned from the first clone tried.
        pub(super) can_clone: Option<bool>,
        pub(super) out: &'a mut Included,
    }

    /// Whether the link at `path` (relative to the worktree) with `target`
    /// leads to a place in the worktree outside every `.git`: relative,
    /// its `..` only at the start and not above the worktree. With `..`
    /// only before the folders it names, every folder it climbs is a real
    /// one Ovra walked, so other links on its way cannot lead it out.
    pub(super) fn inside(path: &str, target: &str) -> bool {
        if target.is_empty() || target.starts_with('/') || target.contains('\0') {
            return false;
        }
        let mut depth = path.split('/').count().saturating_sub(1);
        let mut named = false;
        for part in target.split('/') {
            match part {
                "" | "." => {}
                ".." if named || depth == 0 => return false,
                ".." => depth -= 1,
                part if part.eq_ignore_ascii_case(".git") => return false,
                _ => named = true,
            }
        }
        true
    }

    /// Why a path could not be opened, for people.
    fn why(e: Errno) -> String {
        match e {
            Errno::LOOP | Errno::NOTDIR => SYMLINK.to_owned(),
            Errno::NOENT => "gone before it was copied".to_owned(),
            Errno::EXIST => "already in the worktree".to_owned(),
            e => format!("cannot be copied: {e}"),
        }
    }

    /// The folder `path`'s parent is in, below `at`, and its last name;
    /// with `make`, missing folders on the way are made.
    pub(crate) fn parent<'p>(
        at: &OwnedFd,
        path: &'p str,
        make: bool,
    ) -> Result<(OwnedFd, &'p str), Errno> {
        let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
        let mut fd = openat(at, ".", FOLDER, Mode::empty())?;
        for part in folders.split('/').filter(|p| !p.is_empty()) {
            if make {
                match mkdirat(&fd, part, Mode::from_raw_mode(0o755)) {
                    Ok(()) | Err(Errno::EXIST) => {}
                    Err(e) => return Err(e),
                }
            }
            fd = openat(&fd, part, FOLDER, Mode::empty())?;
        }
        Ok((fd, name))
    }

    impl Copy<'_> {
        pub(super) fn file(&mut self, path: &str) {
            let copied = parent(&self.from, path, false).and_then(|(from, name)| {
                let (to, _) = parent(&self.to, path, true)?;
                self.copy(&from, &to, name, path, false)
            });
            if let Err(e) = copied {
                self.out.skipped.push(skip(path, &why(e)));
            }
        }

        pub(super) fn folder(&mut self, path: &str) {
            if self.can_clone == Some(false) {
                self.out.skipped.push(skip(&format!("{path}/"), NO_CLONE));
                return;
            }
            let opened = parent(&self.from, path, false).and_then(|(from, name)| {
                let (to, _) = parent(&self.to, path, true)?;
                let from = openat(&from, name, FOLDER, Mode::empty())?;
                mkdirat(&to, name, Mode::from_raw_mode(0o755))?;
                Ok((from, openat(&to, name, FOLDER, Mode::empty())?))
            });
            let (from, to) = match opened {
                Ok(fds) => fds,
                Err(e) => return self.out.skipped.push(skip(&format!("{path}/"), &why(e))),
            };
            self.cloned = 0;
            if self.walk(&from, &to, path).is_ok() {
                self.out.copied.push(IncludedFile {
                    path: format!("{path}/"),
                    bytes: self.cloned,
                    hash: String::new(),
                });
            } else {
                // The first clone failed: only folders and links were made,
                // and removing them follows no link.
                let _ = std::fs::remove_dir_all(self.dir.join(path));
                self.out
                    .skipped
                    .retain(|s| !s.path.starts_with(&format!("{path}/")));
                self.out.skipped.push(skip(&format!("{path}/"), NO_CLONE));
            }
        }

        /// Clones everything in `from` into `to`; `Err` only when cloning
        /// turned out not to work at all.
        fn walk(&mut self, from: &OwnedFd, to: &OwnedFd, path: &str) -> Result<(), ()> {
            let Ok(mut entries) = Dir::read_from(from) else {
                self.out.skipped.push(skip(path, "cannot be read"));
                return Ok(());
            };
            let mut names = Vec::new();
            while let Some(Ok(entry)) = entries.read() {
                let name = entry.file_name().to_bytes();
                if name != b"." && name != b".." {
                    names.push(name.to_vec());
                }
            }
            names.sort();
            for name in names {
                let Ok(name) = String::from_utf8(name) else {
                    self.out
                        .skipped
                        .push(skip(path, "holds a name that is not UTF-8"));
                    continue;
                };
                let inner = format!("{path}/{name}");
                if name.eq_ignore_ascii_case(".git") {
                    self.out.skipped.push(skip(&inner, "under .git"));
                    continue;
                }
                let kind = rustix::fs::statat(from, name.as_str(), AtFlags::SYMLINK_NOFOLLOW)
                    .map(|st| FileType::from_raw_mode(st.st_mode));
                let done = match kind {
                    Ok(FileType::Directory) => openat(from, name.as_str(), FOLDER, Mode::empty())
                        .and_then(|sub_from| {
                            mkdirat(to, name.as_str(), Mode::from_raw_mode(0o755))?;
                            let sub_to = openat(to, name.as_str(), FOLDER, Mode::empty())?;
                            Ok((sub_from, sub_to))
                        })
                        .map(|(sub_from, sub_to)| self.walk(&sub_from, &sub_to, &inner)),
                    Ok(FileType::Symlink) => self.link(from, to, &name, &inner).map(Ok),
                    Ok(_) => self.copy(from, to, &name, &inner, true).map(Ok),
                    Err(e) => Err(e),
                };
                match done {
                    Ok(Ok(())) => {}
                    Ok(Err(())) => return Err(()),
                    Err(Errno::NOTSUP) if self.can_clone == Some(false) => return Err(()),
                    Err(e) => self.out.skipped.push(skip(&inner, &why(e))),
                }
            }
            Ok(())
        }

        /// Makes the link `name` in a cloned folder again in `to` (`path`
        /// names it) when [`inside`] says where it leads stays in the
        /// worktree: package managers' own links (`.bin`, pnpm's layout).
        /// What it leads to is never opened.
        fn link(
            &mut self,
            from: &OwnedFd,
            to: &OwnedFd,
            name: &str,
            path: &str,
        ) -> Result<(), Errno> {
            let target = readlinkat(from, name, Vec::new())?;
            match target.into_string() {
                Ok(target) if inside(path, &target) => symlinkat(target.as_str(), to, name),
                _ => {
                    self.out.skipped.push(skip(path, SYMLINK));
                    Ok(())
                }
            }
        }

        /// Copies the regular file `name` from `from` into `to` (`path`
        /// names it), cloned where it can be; `only_clone` for files in a
        /// folder. `NOTSUP` when it could only be copied plainly.
        fn copy(
            &mut self,
            from: &OwnedFd,
            to: &OwnedFd,
            name: &str,
            path: &str,
            only_clone: bool,
        ) -> Result<(), Errno> {
            let source = openat(from, name, SOURCE, Mode::empty())?;
            let stat = fstat(&source)?;
            if FileType::from_raw_mode(stat.st_mode) != FileType::RegularFile {
                // A link opened without following it fails with `LOOP`
                // already; this is a FIFO, socket or device.
                self.out.skipped.push(skip(path, "not a regular file"));
                return Ok(());
            }
            let mode = Mode::from_raw_mode(stat.st_mode & 0o777);
            let source = File::from(source);
            let bytes = u64::try_from(stat.st_size).unwrap_or(0);
            let mut cloned = None;
            if self.can_clone != Some(false) {
                match (self.clone)(&source, to, name, mode) {
                    Ok(target) => cloned = Some(target),
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(Errno::EXIST),
                    Err(_) => {}
                }
                self.can_clone.get_or_insert(cloned.is_some());
            }
            let unwritten = |reason: &str, out: &mut Included| {
                let _ = unlinkat(to, name, AtFlags::empty());
                out.skipped.push(skip(path, reason));
            };
            let mut target = match cloned {
                // Not read back: a folder's files are never checked later,
                // and reading them would cost what cloning saved.
                Some(_) if only_clone => {
                    self.cloned += bytes;
                    return Ok(());
                }
                Some(target) => target,
                None if only_clone => {
                    if self.can_clone == Some(false) {
                        return Err(Errno::NOTSUP);
                    }
                    self.out.skipped.push(skip(path, "could not be cloned"));
                    return Ok(());
                }
                None if self.plain + bytes > self.cap => {
                    let over = "over the 256 MiB for plain copies";
                    self.out.skipped.push(skip(path, over));
                    return Ok(());
                }
                None => {
                    let target = File::from(openat(to, name, TARGET, mode)?);
                    // At most the size checked against the cap, and only a
                    // file that kept it: one being written may grow meanwhile.
                    match io::copy(&mut io::Read::take(&source, bytes), &mut &target) {
                        Ok(n) if n == bytes => {}
                        Ok(_) => {
                            unwritten("changed while it was copied", self.out);
                            return Ok(());
                        }
                        Err(e) => {
                            unwritten(&format!("cannot be copied: {e}"), self.out);
                            return Ok(());
                        }
                    }
                    self.plain += bytes;
                    target
                }
            };
            match hash(&mut target).and_then(|hash| Ok((hash, target.metadata()?.len()))) {
                Ok((hash, bytes)) => self.out.copied.push(IncludedFile {
                    path: path.to_owned(),
                    bytes,
                    hash,
                }),
                Err(e) => unwritten(&format!("cannot be read back: {e}"), self.out),
            }
            Ok(())
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, File};
    use std::io;
    use std::os::fd::OwnedFd;
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};

    use ovra_services::{Included, Worktrees as _};
    use rustix::fs::Mode;

    use super::{NO_CLONE, SYMLINK, copy_in};
    use crate::GitWorktrees;
    use crate::tests::{Repo, read};

    fn no_clone(_: &File, _: &OwnedFd, _: &str, _: Mode) -> io::Result<File> {
        Err(io::ErrorKind::Unsupported.into())
    }

    /// Stands in for a volume that clones.
    fn fake_clone(from: &File, to: &OwnedFd, name: &str, mode: Mode) -> io::Result<File> {
        let target = File::from(rustix::fs::openat(to, name, super::unix::TARGET, mode)?);
        io::copy(&mut &*from, &mut &target)?;
        Ok(target)
    }

    fn skipped(included: &Included) -> Vec<(&str, &str)> {
        let skipped = included.skipped.iter();
        skipped
            .map(|s| (s.path.as_str(), s.reason.as_str()))
            .collect()
    }

    fn copied(included: &Included) -> Vec<(&str, u64)> {
        let copied = included.copied.iter();
        copied.map(|c| (c.path.as_str(), c.bytes)).collect()
    }

    /// A repository whose main checkout holds ignored files, and a worker's
    /// worktree of it.
    async fn setup(list: &str) -> (Repo, std::path::PathBuf) {
        let ignore = ".gitignore";
        let rules = "*.env\n*.local\nnode_modules/\n";
        let repo = Repo::new(&[
            (ignore, rules),
            (".worktreeinclude", list),
            ("config/app.toml", "a\n"),
        ]);
        let root = &repo.root;
        crate::tests::put(root, "config/db.local", "db\n");
        crate::tests::put(root, ".env", "TOKEN=1\n");
        crate::tests::put(root, "sub/.env", "SUB=1\n");
        crate::tests::put(root, "other.env", "no\n");
        crate::tests::put(root, "notes.log", "untracked, not ignored\n");
        crate::tests::put(root, "node_modules/pkg/index.js", "js\n");
        crate::tests::put(root, "node_modules/pkg/.git/config", "nested\n");
        crate::tests::put(repo.tmp.path(), "outside.txt", "outside\n");
        let outside = repo.tmp.path().join("outside.txt");
        symlink(&outside, root.join("link.env")).unwrap_or_else(|e| panic!("{e}"));
        symlink(&outside, root.join("node_modules/pkg/link.js")).unwrap_or_else(|e| panic!("{e}"));
        // Links as package managers make them, and ones that lead out of
        // the worktree or into `.git`.
        for (link, target) in [
            ("node_modules/.bin/tool", "../pkg/index.js"),
            ("node_modules/up", "../../outside.txt"),
            ("node_modules/odd", "pkg/../../outside.txt"),
            ("node_modules/git", "../.git/config"),
        ] {
            let link = root.join(link);
            if let Some(folder) = link.parent() {
                fs::create_dir_all(folder).unwrap_or_else(|e| panic!("{e}"));
            }
            symlink(target, link).unwrap_or_else(|e| panic!("{e}"));
        }
        let w = GitWorktrees::new();
        let (_, wt) = repo.worker(&w).await;
        (repo, wt)
    }

    #[tokio::test]
    async fn only_listed_ignored_files_are_copied_and_never_through_a_link() {
        let list = ".env\n*.log\nlink.env\nnode_modules/\nconfig/\n";
        let (repo, wt) = setup(list).await;
        let included = copy_in(&repo.root, &wt, 1 << 20, no_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        // `config/` is not ignored as a whole: only what is ignored in it.
        let files = [(".env", 8), ("config/db.local", 3), ("sub/.env", 6)];
        assert_eq!(copied(&included), files);
        assert_eq!(
            skipped(&included),
            [("link.env", SYMLINK), ("node_modules/", NO_CLONE)]
        );
        assert_eq!(read(&wt, ".env").as_deref(), Some("TOKEN=1\n"));
        assert!(!wt.join("other.env").exists());
        assert!(!wt.join("node_modules").exists());
        assert!(fs::symlink_metadata(wt.join("link.env")).is_err());
        let hash = &included.copied[0].hash;
        let mut file = File::open(wt.join(".env")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(super::hash(&mut file).ok().as_ref(), Some(hash));

        // Without the list only folders are cloned, and this volume cannot.
        fs::remove_file(repo.root.join(".worktreeinclude")).unwrap_or_else(|e| panic!("{e}"));
        let none = copy_in(&repo.root, &wt, 1 << 20, no_clone);
        assert_eq!(none.ok(), Some(Included::default()));
        assert!(!wt.join("node_modules").exists());
    }

    #[tokio::test]
    async fn a_list_of_files_alone_keeps_the_warm_folders() {
        // How Claude Code's users write it: secrets only, no folders.
        let (repo, wt) = setup("/.env\n").await;
        let included = copy_in(&repo.root, &wt, 1 << 20, fake_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        // Only what the person listed is reported.
        assert_eq!(copied(&included), [(".env", 8)]);
        assert_eq!(
            read(&wt, "node_modules/pkg/index.js").as_deref(),
            Some("js\n")
        );
        // A list that names a warm folder reports it as the person's, once.
        let (repo, wt) = setup("node_modules/\n").await;
        let included = copy_in(&repo.root, &wt, 1 << 20, fake_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(copied(&included), [("node_modules/", 3)]);
    }

    #[tokio::test]
    async fn without_a_list_dependency_and_build_folders_are_cloned() {
        let (repo, wt) = setup("").await;
        fs::remove_file(repo.root.join(".worktreeinclude")).unwrap_or_else(|e| panic!("{e}"));
        // Named like build output, but not ignored: work, not a cache.
        crate::tests::put(&repo.root, "ui/target/debug/app", "bin\n");
        let included = copy_in(&repo.root, &wt, 1 << 20, fake_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        // Neither what went in nor what was left out is the person's.
        assert_eq!(included, Included::default());
        assert_eq!(
            read(&wt, "node_modules/pkg/index.js").as_deref(),
            Some("js\n")
        );
        assert!(!wt.join(".env").exists());
        assert!(!wt.join("config/db.local").exists());
        assert!(!wt.join("ui/target").exists());
    }

    #[test]
    fn a_link_is_made_again_only_when_it_stays_in_the_worktree() {
        use super::unix::inside;
        for (path, target, ok) in [
            ("node_modules/.bin/vite", "../vite/bin/vite.js", true),
            ("node_modules/a", ".pnpm/a@1/node_modules/a", true),
            ("ui/node_modules/@x/y", "../../../packages/y", true),
            ("node_modules/a", "..", true),
            ("node_modules/a", "../..", false),
            ("node_modules/a", "/etc/passwd", false),
            ("node_modules/a", "b/../../..", false),
            ("node_modules/a", "../.git/hooks", false),
            ("node_modules/a", "../x/.GIT", false),
            ("node_modules/a", "", false),
        ] {
            assert_eq!(inside(path, target), ok, "{path} -> {target}");
        }
    }

    #[tokio::test]
    async fn folders_are_cloned_without_links_or_git_folders() {
        let (repo, wt) = setup("node_modules/\n/.env\n").await;
        // Clones do not count toward the cap for plain copies.
        let included = copy_in(&repo.root, &wt, 0, fake_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        // A cloned folder is one entry, its files not read back.
        assert_eq!(copied(&included), [(".env", 8), ("node_modules/", 3)]);
        assert_eq!(included.copied[1].hash, "");
        assert_eq!(
            skipped(&included),
            [
                ("node_modules/git", SYMLINK),
                ("node_modules/odd", SYMLINK),
                ("node_modules/pkg/.git", "under .git"),
                ("node_modules/pkg/link.js", SYMLINK),
                ("node_modules/up", SYMLINK),
            ]
        );
        assert_eq!(
            read(&wt, "node_modules/pkg/index.js").as_deref(),
            Some("js\n")
        );
        let tool = fs::read_link(wt.join("node_modules/.bin/tool"));
        assert_eq!(tool.ok(), Some("../pkg/index.js".into()));
        assert_eq!(read(&wt, "node_modules/.bin/tool").as_deref(), Some("js\n"));
        assert!(!wt.join("node_modules/pkg/.git").exists());
    }

    /// The volume's own clone: APFS (the macOS runners), btrfs and XFS
    /// clone, other volumes do not. Run with `TMPDIR` on a btrfs mount to
    /// check Linux.
    #[tokio::test]
    async fn the_volume_clones_where_it_can() {
        let (repo, wt) = setup("node_modules/\n/.env\n").await;
        let script = repo.root.join("node_modules/pkg/index.js");
        let exec = fs::Permissions::from_mode(0o4755);
        fs::set_permissions(&script, exec).unwrap_or_else(|e| panic!("{e}"));
        // Read-only files, as package stores leave them, clone too; the
        // first one tried must not turn cloning off.
        let first = repo.root.join("node_modules/a-read-only.js");
        fs::write(&first, "ro\n").unwrap_or_else(|e| panic!("{e}"));
        let read_only = fs::Permissions::from_mode(0o444);
        fs::set_permissions(&first, read_only.clone()).unwrap_or_else(|e| panic!("{e}"));
        fs::set_permissions(repo.root.join(".env"), read_only).unwrap_or_else(|e| panic!("{e}"));
        let included = copy_in(&repo.root, &wt, 1 << 20, super::clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        let cloned = !skipped(&included).contains(&("node_modules/", NO_CLONE));
        if cfg!(target_os = "macos") {
            assert!(cloned, "{:?}", included.skipped);
        }
        let cloned_file = wt.join("node_modules/pkg/index.js");
        if cloned {
            assert_eq!(copied(&included), [(".env", 8), ("node_modules/", 6)]);
            let ro = fs::metadata(wt.join("node_modules/a-read-only.js"));
            assert_eq!(ro.map(|m| m.permissions().mode() & 0o777).ok(), Some(0o444));
            assert_eq!(
                read(&wt, "node_modules/pkg/index.js").as_deref(),
                Some("js\n")
            );
            // The mode a plain copy gets: no set-id bits, owned by Ovra.
            let meta = fs::metadata(&cloned_file).unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(meta.permissions().mode() & 0o7777, 0o755);
            assert_eq!(meta.uid(), rustix::process::getuid().as_raw());
            // A clone, not a link: changing it leaves the main checkout.
            crate::tests::put(&wt, "node_modules/pkg/index.js", "changed\n");
            assert_eq!(
                read(&repo.root, "node_modules/pkg/index.js").as_deref(),
                Some("js\n")
            );
        } else {
            assert_eq!(copied(&included), [(".env", 8)]);
            assert!(!wt.join("node_modules").exists());
        }
    }

    #[tokio::test]
    async fn plain_copies_stop_at_the_cap() {
        let (repo, wt) = setup(".env\nsub/.env\n").await;
        let included = copy_in(&repo.root, &wt, 10, no_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(copied(&included), [(".env", 8)]);
        let over = "over the 256 MiB for plain copies";
        assert_eq!(skipped(&included), [("sub/.env", over)]);
        assert!(!wt.join("sub/.env").exists());
    }

    /// `(file, length)`: [`resize`] sets `file` to `length` bytes.
    static RESIZE: std::sync::Mutex<Option<(std::path::PathBuf, u64)>> =
        std::sync::Mutex::new(None);

    /// Cannot clone, and changes the source's size between its check
    /// and its copy, as a file being written would.
    fn resize(_: &File, _: &OwnedFd, _: &str, _: Mode) -> io::Result<File> {
        let to = RESIZE.lock().ok().and_then(|mut r| r.take());
        if let Some((file, len)) = to {
            fs::OpenOptions::new()
                .write(true)
                .open(file)?
                .set_len(len)?;
        }
        Err(io::ErrorKind::Unsupported.into())
    }

    #[tokio::test]
    async fn a_file_that_grows_or_shrinks_while_copied_keeps_to_the_cap() {
        let (repo, wt) = setup(".env\n").await;
        let set = |len| {
            let file = repo.root.join(".env");
            *RESIZE.lock().unwrap_or_else(|e| e.into_inner()) = Some((file, len));
        };
        set(1 << 20);
        let included = copy_in(&repo.root, &wt, 10, resize);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        // The 8 bytes it had when checked, not the MiB it grew to.
        assert_eq!(copied(&included), [(".env", 8)]);
        assert_eq!(fs::metadata(wt.join(".env")).map(|m| m.len()).ok(), Some(8));

        fs::remove_file(wt.join(".env")).unwrap_or_else(|e| panic!("{e}"));
        set(2);
        fs::write(repo.root.join(".env"), "A=1\nB=2\n").unwrap_or_else(|e| panic!("{e}"));
        let included = copy_in(&repo.root, &wt, 10, resize);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(copied(&included), [("sub/.env", 6)]);
        let changed = "changed while it was copied";
        assert_eq!(skipped(&included), [(".env", changed)]);
        assert!(!wt.join(".env").exists());
    }

    #[tokio::test]
    async fn copies_block_removal_only_once_changed() {
        let (repo, wt) = setup(".env\n").await;
        let included = copy_in(&repo.root, &wt, 1 << 20, no_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(copied(&included), [(".env", 8), ("sub/.env", 6)]);
        // Same size, other content.
        crate::tests::put(&wt, "sub/.env", "SUB=2\n");
        let w = GitWorktrees::new();
        let remove = || w.remove(repo.root.clone(), wt.clone(), included.copied.clone());
        let refused = remove().await.err().map(|e| e.message);
        assert!(
            refused.as_ref().is_some_and(|m| m.ends_with(": sub/.env")),
            "{refused:?}"
        );

        crate::tests::put(&wt, "sub/.env", "SUB=1\n");
        let removed = remove().await;
        assert!(removed.is_ok(), "{removed:?}");
        assert!(!wt.exists());
    }

    #[tokio::test]
    async fn files_in_a_cloned_folder_never_block_removal() {
        // `build/*` makes git name each file, not the folder.
        let files = [
            (".gitignore", "build/*\n"),
            (".worktreeinclude", "build/\n"),
        ];
        let repo = Repo::new(&files);
        crate::tests::put(&repo.root, "build/out.bin", "x\n");
        let w = GitWorktrees::new();
        let (_, wt) = repo.worker(&w).await;
        let included = copy_in(&repo.root, &wt, 0, fake_clone);
        let included = included.unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(copied(&included), [("build/", 2)]);
        // Changed, and a new file beside it: still build output.
        crate::tests::put(&wt, "build/out.bin", "y\n");
        crate::tests::put(&wt, "build/new.bin", "z\n");
        let removed = w
            .remove(repo.root.clone(), wt.clone(), included.copied)
            .await;
        assert!(removed.is_ok(), "{removed:?}");
        assert!(!wt.exists());
    }

    #[test]
    fn a_folder_swapped_for_a_link_is_never_followed() {
        let tmp = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let (top, real) = (tmp.path().join("top"), tmp.path().join("real"));
        fs::create_dir_all(&top).unwrap_or_else(|e| panic!("{e}"));
        crate::tests::put(&real, "x.env", "secret\n");
        symlink(&real, top.join("config")).unwrap_or_else(|e| panic!("{e}"));
        let top = rustix::fs::open(
            &top,
            rustix::fs::OFlags::DIRECTORY,
            rustix::fs::Mode::empty(),
        );
        let top = top.unwrap_or_else(|e| panic!("{e}"));
        let opened = super::unix::parent(&top, "config/x.env", false).map(|_| ());
        assert!(opened.is_err());
    }
}
