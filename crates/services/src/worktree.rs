//! Task copies (worktrees), merges and review diffs.

use super::*;
use crate::path::RelPath;
use crate::protocol::git::Hunk;
use crate::protocol::orchestration::DiskUsage;
use crate::protocol::review::ChangeKind;
use crate::protocol::{ErrorCode, ProtocolError};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Debug;
use std::path::PathBuf;
use std::time::Duration;

/// A worktree made for an isolated session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    pub branch: String,
    /// The commit it started from.
    pub base: String,
}

/// A file of a tree, as [`Worktrees::read`] finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    pub size: u64,
    /// `None` when the file is larger than asked for.
    pub bytes: Option<Vec<u8>>,
}

/// One changed file between a base commit and a working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    pub path: String,
    pub kind: ChangeKind,
    /// The old path of a rename.
    pub from: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    /// Names the content of the new side (empty for a deletion): equal
    /// versions mean equal content and mode. Review fingerprints use it.
    pub version: String,
}

/// Git worktrees, snapshots and diffs for review (implemented by
/// `ovra-worktree`; ADR 0005). Directories are absolute; paths are relative
/// to them and already validated.
pub trait Worktrees: Send + Sync + Debug {
    /// Records the working tree of `dir`, uncommitted and untracked files
    /// included (ignored files excluded), as a commit, without touching HEAD,
    /// the index or the stash. Returns the commit id.
    fn snapshot(&self, dir: PathBuf) -> BoxFuture<'_, Result<String>>;
    /// Adds a worktree of the repository at `root` at `dir`, on a new
    /// `branch` that starts at `base`.
    fn create(
        &self,
        root: PathBuf,
        dir: PathBuf,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<WorktreeInfo>>;
    /// Files that differ between `base` and the working tree of `dir`.
    fn changes(&self, dir: PathBuf, base: String) -> BoxFuture<'_, Result<Vec<Delta>>>;
    /// The working tree of `dir` as it is now, for `diff` and `patches`
    /// right away. Unlike a snapshot it is not kept: `git gc` may drop it.
    /// `NotFound` when the folder `dir` is gone.
    fn look(&self, dir: PathBuf) -> BoxFuture<'_, Result<String>>;
    /// The regular file at `path` in `tree` (a snapshot or look of `dir`'s
    /// repository), as git stores it: never read from the working tree, so
    /// no link on disk is followed. `None` where `tree` has no regular file
    /// there (nothing, a folder, a symlink, a submodule). Its bytes only up
    /// to `max`; a larger file comes with its size alone.
    fn read(
        &self,
        dir: PathBuf,
        tree: String,
        path: RelPath,
        max: u64,
    ) -> BoxFuture<'_, Result<Option<TreeFile>>>;
    /// The files of `dir`'s repository that run code or change what git
    /// does and that no review diff shows: its config, `info/attributes`
    /// and `info/exclude`, and the hooks folder (`core.hooksPath`, or
    /// `.git/hooks`). Compared at review time with what they were when the
    /// session started (SEC-5).
    fn git_files(&self, dir: PathBuf) -> BoxFuture<'_, Result<GitFiles>>;
    /// Files that differ between two commits (snapshots) or looks of the
    /// repository at `dir`; the working tree is not read.
    fn diff(&self, dir: PathBuf, from: String, to: String) -> BoxFuture<'_, Result<Vec<Delta>>>;
    /// The unified diff of `paths`, `base` to the working tree, in one
    /// piece (one call however many files: reviews can be large).
    fn patch(
        &self,
        dir: PathBuf,
        base: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<String>>;
    /// The unified diff of each of `paths` between two commits or looks,
    /// by path (empty without changes), from one diff.
    fn patches(
        &self,
        dir: PathBuf,
        from: String,
        to: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<BTreeMap<String, String>>>;
    /// Puts `paths` back as they are in `base` (deleting files `base` lacks).
    fn restore(&self, dir: PathBuf, base: String, paths: Vec<RelPath>)
    -> BoxFuture<'_, Result<()>>;
    /// Takes one hunk back out of the working tree of `dir`: `hunk` is a
    /// hunk of the diff of `path` from `base` to the working tree (with
    /// three lines of context), and the lines it covers go back to its old
    /// side. Refused (`Conflict`) when the file no longer holds the hunk's
    /// new side at its lines, when `base` does not hold its old side there
    /// (the hunk is stale), when `path` is not a plain file (a folder, a
    /// symlink, a file under a symlinked folder) here or in `base`, and
    /// for a file that is not UTF-8.
    fn revert_hunk(
        &self,
        dir: PathBuf,
        base: String,
        path: RelPath,
        hunk: Hunk,
    ) -> BoxFuture<'_, Result<()>>;
    /// Writes `paths` as they are in `tree` (a snapshot or look of a
    /// worktree of the same repository: what the person reviewed, not what
    /// is on disk by now) into `into`. A file in `into` that no longer
    /// matches `base` is skipped and returned as a conflict, unless it
    /// already matches `tree` (another worker's identical version was kept).
    fn apply(
        &self,
        tree: String,
        base: String,
        into: PathBuf,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Vec<String>>>;
    /// Writes `paths` as they are in `tree` (as for `apply`) into `into`
    /// whatever `into` holds now: the person chose the worker's version.
    /// `into` is snapshotted first so this can be undone with `restore`.
    /// Paths that cannot be written safely (a folder, a symlink) are
    /// skipped.
    fn take(
        &self,
        tree: String,
        into: PathBuf,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Taken>>;
    /// Commits exactly `paths` in `dir` with `message`; returns the commit id.
    fn commit(
        &self,
        dir: PathBuf,
        paths: Vec<RelPath>,
        message: String,
    ) -> BoxFuture<'_, Result<String>>;
    /// Removes the worktree at `dir` from the repository at `root`. Its
    /// branch is kept. Refused (`Conflict`, naming them) while it holds
    /// ignored files outside ignored folders, such as a `.env`: those are
    /// in no snapshot and would be lost. Files in `included` (from
    /// [`Worktrees::include`]) do not count while they still have the size
    /// and hash they were copied with: the original is in the main checkout.
    /// Once the folder `root` is gone it runs from the repository `dir`
    /// belongs to; with both gone there is nothing left to remove.
    fn remove(
        &self,
        root: PathBuf,
        dir: PathBuf,
        included: Vec<IncludedFile>,
    ) -> BoxFuture<'_, Result<()>>;
    /// Copies the ignored files and folders that `root`'s `.worktreeinclude`
    /// lists from the main checkout at `root` into the new worktree at
    /// `dir` (`docs/specs/worktree-setup.md`): never through a symlink,
    /// never under `.git`, never outside `dir`; folders only as
    /// copy-on-write clones, plain copies up to a total cap. Nothing to do
    /// without the file.
    fn include(&self, root: PathBuf, dir: PathBuf) -> BoxFuture<'_, Result<Included>>;
    /// The size of `dir` on disk, walking for at most `budget`.
    fn usage(&self, dir: PathBuf, budget: Duration) -> BoxFuture<'_, Result<DiskUsage>>;
    /// Readies the folder in the project at `root` that holds its tasks'
    /// copies (`docs/specs/copies-in-project.md`): `<root>/.ovra-copies`,
    /// kept out of git, Spotlight and Time Machine. `None`: copies stay in
    /// Ovra's data folder (a project a cloud service syncs, or whose
    /// `.git` is not its own folder).
    fn copies_dir(&self, _root: PathBuf) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        Box::pin(async { Ok(None) })
    }
    /// Removes the build output in the worktree at `dir`: ignored folders
    /// only a build makes (`target`, `.build`), never what `included`
    /// copied in, never through a link. Answers the folders removed.
    fn drop_built(
        &self,
        _dir: PathBuf,
        _included: Vec<IncludedFile>,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// `git worktree lock` of the worktree at `dir` in the repository at
    /// `root`, so the person's `git worktree prune` or `remove` leaves it.
    /// Locking a locked worktree again is fine.
    fn lock(&self, root: PathBuf, dir: PathBuf, reason: String) -> BoxFuture<'_, Result<()>>;
    /// Undoes [`Worktrees::lock`]; an unlocked worktree is fine.
    fn unlock(&self, root: PathBuf, dir: PathBuf) -> BoxFuture<'_, Result<()>>;
    /// Hands the worktree at `dir`, made ahead with no task
    /// (`docs/specs/ready-copy.md`), to a task: its branch `from`, which
    /// must be what it has checked out, and its index and tracked files
    /// are reset to `base`, a snapshot of the repository at `root`, then
    /// the branch is renamed to `branch`, which must not exist. Ignored
    /// and untracked files stay; no hook runs.
    fn reuse(
        &self,
        root: PathBuf,
        dir: PathBuf,
        from: String,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (root, dir, from, branch, base);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "a worktree cannot be reused here",
            ))
        })
    }
    /// Renames the branch `from`, which the worktree at `dir` has checked
    /// out, to `to`, which must not exist, in the repository at `root`.
    /// Refused (`Conflict`) when `from` was ever pushed: it has an upstream
    /// or a remote-tracking branch of that name. No hook runs.
    fn rename_branch(
        &self,
        root: PathBuf,
        dir: PathBuf,
        from: String,
        to: String,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (root, dir, from, to);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "a branch cannot be renamed here",
            ))
        })
    }
    /// Bytes free for Ovra on the volume that holds `dir`, which exists;
    /// a new worktree waits while it is low (`docs/specs/worktree-setup.md`).
    /// `Unavailable` where it cannot be asked, which waits for nothing.
    fn free_space(&self, dir: PathBuf) -> BoxFuture<'_, Result<u64>> {
        let _ = dir;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "free disk space is not known here",
            ))
        })
    }
    /// Lets go of every snapshot of the repository at `root` (its main
    /// checkout and its worktrees) except those in `keep`, so that git can
    /// collect them. The core calls it when reviews no longer need them.
    fn prune_snapshots(&self, root: PathBuf, keep: Vec<String>) -> BoxFuture<'_, Result<()>>;
    /// Commits the changes from `start` to `reviewed` on top of `base`
    /// (commits of the repository at `root`) without a working tree: a
    /// three-way merge with `start` as the merge base, so what both hold
    /// (the person's uncommitted work in a worker's start snapshot) drops
    /// out. The commit has `base` as its only parent, `message`, and
    /// `author` (`None`: the person's `user.name` and `user.email`); no
    /// hooks run, and it is signed when the person's config says so.
    fn pick(
        &self,
        root: PathBuf,
        base: String,
        start: String,
        reviewed: String,
        message: String,
        author: Option<CommitAuthor>,
    ) -> BoxFuture<'_, Result<Picked>>;
    /// Deletes a worker's `branch` in the repository at `root`. Refused
    /// (`Conflict`) while it has commits that are neither in `base` nor in
    /// HEAD. A branch that is already gone is fine.
    fn delete_branch(
        &self,
        root: PathBuf,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<()>>;
    /// Merges the changes from `base` to `main` into those from `base` to
    /// `mine` (commits of the repository at `root`, `mine` a snapshot of a
    /// worker's worktree): `git merge-tree` with `base` as the merge base,
    /// no hooks (`docs/specs/main-moved.md`). The result is a commit on
    /// `main`; a file both sides changed in the same place holds conflict
    /// markers there and is listed.
    fn merge(
        &self,
        root: PathBuf,
        base: String,
        mine: String,
        main: String,
    ) -> BoxFuture<'_, Result<Merged>> {
        let _ = (root, base, mine, main);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "updating a worktree from the project is not available here",
            ))
        })
    }
    /// Merges `from` (a local branch, or a remote one as `origin/x`) into
    /// the local branch `into` of the repository at `root`
    /// (`docs/specs/task-git.md`): `git merge-tree` of their heads, no
    /// hooks. Clean, the merge commit is made, as the person (signed when
    /// their config says so), with `message` and the two heads as parents;
    /// no branch moves. With conflicts nothing is committed.
    fn merge_branches(
        &self,
        root: PathBuf,
        into: String,
        from: String,
        message: String,
    ) -> BoxFuture<'_, Result<BranchMerge>> {
        let _ = (root, into, from, message);
        Box::pin(async { Err(no_branch_merges()) })
    }
    /// Commits `tree` (a merged tree from [`Worktrees::merge_branches`])
    /// with each of `paths` as it is in `resolved` (a snapshot of a
    /// worktree of the same repository; a path it lacks is deleted), as
    /// the person, with `parents`. Refused (`Conflict`, naming them) while
    /// one of them still holds a line that starts with `<<<<<<<` or
    /// `>>>>>>>`.
    fn commit_resolved(&self, root: PathBuf, resolve: Resolve) -> BoxFuture<'_, Result<String>> {
        let _ = (root, resolve);
        Box::pin(async { Err(no_branch_merges()) })
    }
    /// Moves the local branch `branch` from `old` to `new`, a commit that
    /// holds `old`. When the main checkout at `root` has it checked out,
    /// as `git merge --ff-only` there without hooks: refused (`Conflict`)
    /// when that would overwrite uncommitted changes. Refused when another
    /// worktree has it checked out or it is no longer at `old`.
    fn advance(
        &self,
        root: PathBuf,
        branch: String,
        old: String,
        new: String,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (root, branch, old, new);
        Box::pin(async { Err(no_branch_merges()) })
    }
}

fn no_branch_merges() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "merging branches is not available here",
    )
}

/// What [`Worktrees::merge_branches`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMerge {
    /// The head of `into` it merged into.
    pub into: String,
    /// The head of `from` it merged.
    pub from: String,
    pub outcome: MergeOutcome,
}

/// How a [`BranchMerge`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// `from` is in `into` already: nothing to do.
    UpToDate,
    /// The merge commit's id.
    Commit(String),
    /// Nothing was committed: the merged tree, with conflict markers in
    /// the files of `conflicts` (relative to the repository's top) that
    /// `whole` does not list (as [`Merged::whole`]).
    Conflicts {
        tree: String,
        conflicts: Vec<String>,
        whole: Vec<String>,
    },
}

/// What [`Worktrees::commit_resolved`] commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolve {
    pub tree: String,
    pub resolved: String,
    pub paths: Vec<RelPath>,
    pub parents: Vec<String>,
    pub message: String,
}

/// What [`Worktrees::git_files`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitFiles {
    /// The hooks folder relative to the top of the working tree, when
    /// `core.hooksPath` points inside it (`.husky`): its files are in the
    /// diff and marked protected.
    pub hooks_in_tree: Option<String>,
    /// A version of each file (its content, mode or link target), by the
    /// name the review shows: `.git/config`, `.git/hooks/pre-commit`, or
    /// the path itself for a hooks folder outside the repository.
    pub files: BTreeMap<String, String>,
}

impl GitFiles {
    /// What separates a version from the plain `file <hash>` an earlier
    /// build saved for the same file, when it reads only part of it (the
    /// repository's config without Ovra's own branches): `<version>` +
    /// this + `<plain>`.
    pub const EARLIER: &'static str = " ~ ";

    /// Whether `now` is the same version as `was`: the part read, or for a
    /// version an earlier build saved, the plain one.
    pub fn same(was: &str, now: &str) -> bool {
        match now.split_once(Self::EARLIER) {
            None => was == now,
            Some((read, plain)) => was
                .split_once(Self::EARLIER)
                .map_or(was == plain, |(r, _)| r == read),
        }
    }
}

/// One file [`Worktrees::include`] copied, as it was copied, or one folder
/// it cloned whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncludedFile {
    /// Relative to the worktree, `/`-separated; a folder's ends in `/`.
    pub path: String,
    /// A folder's: of the files cloned into it.
    pub bytes: u64,
    /// Names the content (a hash): equal hashes mean equal content. Empty
    /// for a folder: its files are build output nobody wrote by hand, so
    /// nothing reads them back.
    pub hash: String,
}

/// What [`Worktrees::include`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Included {
    /// Files copied or cloned, and folders cloned (one entry each, not
    /// one per file in them).
    pub copied: Vec<IncludedFile>,
    /// Lines and paths left out, each with why, for the setup log.
    pub skipped: Vec<SkippedInclude>,
}

/// A path [`Worktrees::include`] did not copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedInclude {
    pub path: String,
    /// In words for people: "a symlink", "a folder, and this volume cannot
    /// clone", "over the 256 MiB for plain copies".
    pub reason: String,
}

/// Who a [`Worktrees::pick`] commit is by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitAuthor {
    pub name: String,
    pub email: String,
}

/// What [`Worktrees::pick`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    /// The new commit's id.
    Commit(String),
    /// Nothing was committed: these files (relative to the repository's
    /// top) changed on both sides.
    Conflicts(Vec<String>),
}

/// What [`Worktrees::merge`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// The merged commit, its parent `main`.
    pub commit: String,
    /// Files (relative to the repository's top) both sides changed in the
    /// same place.
    pub conflicts: Vec<String>,
    /// Those of `conflicts` that hold no markers: a binary file, or one
    /// side deleted it. The merge kept one side whole.
    pub whole: Vec<String>,
}

/// What [`Worktrees::take`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// A snapshot of `into` from just before: `restore` from it undoes.
    pub undo: String,
    /// A snapshot of `into` right after writing, to tell later edits from
    /// the take.
    pub after: String,
    /// Paths left as they were.
    pub skipped: Vec<String>,
}

impl Worktrees for Unavailable {
    fn snapshot(&self, _: PathBuf) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn create(
        &self,
        _: PathBuf,
        _: PathBuf,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<WorktreeInfo>> {
        Box::pin(async move { self.err() })
    }
    fn changes(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Vec<Delta>>> {
        Box::pin(async move { self.err() })
    }
    fn patch(&self, _: PathBuf, _: String, _: Vec<RelPath>) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn restore(&self, _: PathBuf, _: String, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn revert_hunk(&self, _: PathBuf, _: String, _: RelPath, _: Hunk) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn apply(
        &self,
        _: String,
        _: String,
        _: PathBuf,
        _: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move { self.err() })
    }
    fn commit(&self, _: PathBuf, _: Vec<RelPath>, _: String) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn remove(&self, _: PathBuf, _: PathBuf, _: Vec<IncludedFile>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn include(&self, _: PathBuf, _: PathBuf) -> BoxFuture<'_, Result<Included>> {
        self.later()
    }
    fn usage(&self, _: PathBuf, _: Duration) -> BoxFuture<'_, Result<DiskUsage>> {
        self.later()
    }
    fn lock(&self, _: PathBuf, _: PathBuf, _: String) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn unlock(&self, _: PathBuf, _: PathBuf) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn prune_snapshots(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn look(&self, _: PathBuf) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn read(
        &self,
        _: PathBuf,
        _: String,
        _: RelPath,
        _: u64,
    ) -> BoxFuture<'_, Result<Option<TreeFile>>> {
        Box::pin(async move { self.err() })
    }
    fn git_files(&self, _: PathBuf) -> BoxFuture<'_, Result<GitFiles>> {
        Box::pin(async move { self.err() })
    }
    fn diff(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<Vec<Delta>>> {
        Box::pin(async move { self.err() })
    }
    fn patches(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<BTreeMap<String, String>>> {
        Box::pin(async move { self.err() })
    }
    fn take(&self, _: String, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<Taken>> {
        Box::pin(async move { self.err() })
    }
    fn delete_branch(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn pick(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: String,
        _: String,
        _: Option<CommitAuthor>,
    ) -> BoxFuture<'_, Result<Picked>> {
        self.later()
    }
}
