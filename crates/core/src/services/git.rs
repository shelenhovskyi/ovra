//! The git panel.

use super::*;
use crate::path::RelPath;
use crate::protocol::git::{
    Blame, BranchInfo, CommitFile, CommitInfo, Committed, FileDiff, GitFileText, GitRev, Hunk,
    Pulled, RepoStatus,
};
use std::fmt::Debug;
use std::path::PathBuf;

/// The git panel's operations on a project's main checkout (implemented by
/// `ovra-worktree`, `docs/specs/git-panel.md`). `root` is the project root,
/// absolute; paths are relative to it and already validated. Every call
/// runs the git command line with the person's config, but never a file
/// monitor, an external diff or textconv driver, or a terminal prompt.
pub trait GitService: Send + Sync + Debug {
    /// `git --version`, for the setup check: `None` when git is not
    /// installed.
    fn version(&self) -> BoxFuture<'_, Result<Option<String>>>;
    /// `None` when `root` is not in a git repository.
    fn status(&self, root: PathBuf) -> BoxFuture<'_, Result<Option<RepoStatus>>>;
    /// `git init` in `root`, nothing more: no commit, no remote. `Conflict`
    /// when `root` is already in a repository or has a `.git` of its own;
    /// finding that out never reads the folder's files.
    fn init(&self, root: PathBuf) -> BoxFuture<'_, Result<()>>;
    fn stage(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    fn unstage(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    /// Applies `hunk` (from [`GitService::diff`] of `path`) to the index,
    /// or with `unstage` takes it out; `Conflict` when it no longer applies.
    fn stage_hunk(
        &self,
        root: PathBuf,
        path: RelPath,
        hunk: Hunk,
        unstage: bool,
    ) -> BoxFuture<'_, Result<()>>;
    /// Unstaged changes of `paths` back to the index version; untracked
    /// files deleted. The core snapshots the working tree first.
    fn discard(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    fn commit(
        &self,
        root: PathBuf,
        message: String,
        amend: bool,
    ) -> BoxFuture<'_, Result<Committed>>;
    fn branches(&self, root: PathBuf) -> BoxFuture<'_, Result<Vec<BranchInfo>>>;
    fn switch(&self, root: PathBuf, branch: String) -> BoxFuture<'_, Result<()>>;
    /// Stops a [`GitService::commit`], [`GitService::switch`] or switching
    /// [`GitService::create_branch`] running in `root`, with everything it
    /// started; that call answers `Conflict`.
    fn cancel(&self, root: PathBuf) -> BoxFuture<'_, Result<()>>;
    fn create_branch(&self, root: PathBuf, name: String, switch: bool)
    -> BoxFuture<'_, Result<()>>;
    fn diff(&self, root: PathBuf, path: RelPath, staged: bool) -> BoxFuture<'_, Result<FileDiff>>;
    fn show(&self, root: PathBuf, path: RelPath, rev: GitRev)
    -> BoxFuture<'_, Result<GitFileText>>;
    fn blame(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<Blame>>;
    fn log(&self, root: PathBuf, limit: u32) -> BoxFuture<'_, Result<Vec<CommitInfo>>>;
    /// `ORIG_HEAD..HEAD`, as `git.pulled` describes it.
    fn pulled(&self, root: PathBuf) -> BoxFuture<'_, Result<Pulled>>;
    /// The commits of HEAD since `since` (seconds since the Unix epoch)
    /// that touch the project, newest first, merges left out, at most
    /// [`MAX_ACTIVITY_COMMITS`]; each with its changed files relative to
    /// `root`, at most [`MAX_ACTIVITY_FILES`]. Empty outside a repository
    /// or before the first commit.
    fn activity(&self, root: PathBuf, since: i64) -> BoxFuture<'_, Result<GitActivity>>;
    /// How HEAD stands next to the local branch `base`, read only: see
    /// [`Compared`]. `None` when `base` is no local branch or HEAD has no
    /// commit.
    fn compare(&self, root: PathBuf, base: String) -> BoxFuture<'_, Result<Option<Compared>>>;
    /// Where the current branch's upstream lives on a remote, as git's
    /// config says (`%(upstream:remotename)`, `%(upstream:remoteref)`);
    /// `None` without one, or when it is a local branch.
    fn upstream(&self, root: PathBuf) -> BoxFuture<'_, Result<Option<RemoteBranch>>>;
    /// Records that the upstream is at `commit` (already fetched), as
    /// `git fetch` would, and says where HEAD stands next to it. `Conflict`
    /// when the current branch's upstream is no longer `expect` (the person
    /// switched branches meanwhile) or its tracking ref moved while this ran.
    fn record_upstream(
        &self,
        root: PathBuf,
        expect: RemoteBranch,
        commit: String,
    ) -> BoxFuture<'_, Result<Recorded>>;
    /// `git merge --ff-only commit` with the person's hooks; `Conflict` when
    /// the upstream is no longer `expect`, it is no fast-forward or changes
    /// would be overwritten.
    fn fast_forward(
        &self,
        root: PathBuf,
        expect: RemoteBranch,
        commit: String,
    ) -> BoxFuture<'_, Result<()>>;
    /// Makes `remote`'s branch of the same name, just pushed at `commit`,
    /// the upstream of `branch`: records the tracking ref and git's config,
    /// as `git push -u` would. `Conflict` when `branch` is no longer the
    /// current branch or has an upstream already.
    fn set_upstream(
        &self,
        root: PathBuf,
        branch: String,
        remote: String,
        commit: String,
    ) -> BoxFuture<'_, Result<()>>;
}

/// The most commits [`GitService::activity`] returns.
pub const MAX_ACTIVITY_COMMITS: usize = 2_000;

/// The most files [`GitService::activity`] lists for one commit.
pub const MAX_ACTIVITY_FILES: usize = 1_000;

/// What [`GitService::activity`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitActivity {
    pub commits: Vec<CommitStat>,
    /// More commits than [`MAX_ACTIVITY_COMMITS`] were made since then.
    pub truncated: bool,
}

/// The most commits [`GitService::compare`] lists.
pub const MAX_COMPARED_COMMITS: usize = 20;

/// The most files [`GitService::compare`] lists.
pub const MAX_COMPARED_FILES: usize = 40;

/// What [`GitService::compare`] found: HEAD next to a local branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compared {
    /// Commits HEAD has that the branch lacks, and the reverse.
    pub ahead: u32,
    pub behind: u32,
    /// HEAD's own commits, newest first, at most [`MAX_COMPARED_COMMITS`].
    pub commits: Vec<CommitInfo>,
    /// The files HEAD changed since the two parted, relative to `root`, at
    /// most [`MAX_COMPARED_FILES`].
    pub files: Vec<String>,
    /// Files left out after [`MAX_COMPARED_FILES`].
    pub more_files: u32,
}

/// One commit of [`GitActivity`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitStat {
    /// Author time, seconds since the Unix epoch.
    pub time: i64,
    pub files: Vec<CommitFile>,
}

/// A branch on a remote: `git push <remote> HEAD:<branch>` reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub remote: String,
    pub branch: String,
}

/// Where HEAD stands next to a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ancestry {
    /// HEAD is that commit, or has it: nothing to get.
    Has,
    /// The commit has HEAD and more: a fast-forward gets it.
    #[default]
    Behind,
    /// Both have commits the other lacks.
    Diverged,
}

/// What [`GitService::record_upstream`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    pub ancestry: Ancestry,
    /// Whether the tracking ref was somewhere else before.
    pub moved: bool,
}

impl GitService for Unavailable {
    fn version(&self) -> BoxFuture<'_, Result<Option<String>>> {
        self.later()
    }
    fn status(&self, _: PathBuf) -> BoxFuture<'_, Result<Option<RepoStatus>>> {
        self.later()
    }
    fn init(&self, _: PathBuf) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn stage(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn unstage(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn stage_hunk(&self, _: PathBuf, _: RelPath, _: Hunk, _: bool) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn discard(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn commit(&self, _: PathBuf, _: String, _: bool) -> BoxFuture<'_, Result<Committed>> {
        self.later()
    }
    fn branches(&self, _: PathBuf) -> BoxFuture<'_, Result<Vec<BranchInfo>>> {
        self.later()
    }
    fn switch(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn cancel(&self, _: PathBuf) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn create_branch(&self, _: PathBuf, _: String, _: bool) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn diff(&self, _: PathBuf, _: RelPath, _: bool) -> BoxFuture<'_, Result<FileDiff>> {
        self.later()
    }
    fn show(&self, _: PathBuf, _: RelPath, _: GitRev) -> BoxFuture<'_, Result<GitFileText>> {
        self.later()
    }
    fn blame(&self, _: PathBuf, _: RelPath) -> BoxFuture<'_, Result<Blame>> {
        self.later()
    }
    fn log(&self, _: PathBuf, _: u32) -> BoxFuture<'_, Result<Vec<CommitInfo>>> {
        self.later()
    }
    fn pulled(&self, _: PathBuf) -> BoxFuture<'_, Result<Pulled>> {
        self.later()
    }
    fn activity(&self, _: PathBuf, _: i64) -> BoxFuture<'_, Result<GitActivity>> {
        self.later()
    }
    fn compare(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Option<Compared>>> {
        self.later()
    }
    fn upstream(&self, _: PathBuf) -> BoxFuture<'_, Result<Option<RemoteBranch>>> {
        self.later()
    }
    fn record_upstream(
        &self,
        _: PathBuf,
        _: RemoteBranch,
        _: String,
    ) -> BoxFuture<'_, Result<Recorded>> {
        self.later()
    }
    fn fast_forward(&self, _: PathBuf, _: RemoteBranch, _: String) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn set_upstream(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
}
