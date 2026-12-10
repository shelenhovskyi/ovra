//! Pushes and pull requests through the forge.

use super::*;
use crate::protocol::pr::{GhStatus, Issue, IssueSummary, PrCheck, PrDraft, PrInfo, PrStatus};
use crate::protocol::projects::CloneId;
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::PathBuf;
use std::sync::Arc;

/// An open pull request the signed-in person opened ([`Forge::my_pulls`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyPull {
    pub number: u64,
    /// The commit its branch is at.
    pub head: String,
    /// The repository it is in, `HOST/OWNER/REPO`.
    pub repo: String,
    /// The head commit's checks.
    pub checks: Vec<PrCheck>,
}

/// Pushes and pull requests with the person's installed `gh` and `git`
/// (implemented by `ovra-forge`; ADR 0010, `docs/specs/pr-flow.md`). The
/// only service that starts processes using the person's GitHub login: it
/// never reads their credentials, passes remotes by name and removes the
/// user part of any URL in what it reports. `root` is the project root.
pub trait Forge: Send + Sync + Debug {
    /// Whether `gh` is installed and signed in for `remote`'s host.
    fn status(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<GhStatus>>;
    /// `git fetch <remote> <branch>`; returns the commit it is at.
    fn fetch(&self, root: PathBuf, remote: String, branch: String)
    -> BoxFuture<'_, Result<String>>;
    /// `git ls-remote --heads`: the branches of `remote` under `prefix`
    /// (such as `claude/`), each with the commit it is at. Only reads.
    fn heads(
        &self,
        root: PathBuf,
        remote: String,
        prefix: String,
    ) -> BoxFuture<'_, Result<Vec<(String, String)>>> {
        let _ = (root, remote, prefix);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this forge lists no branches",
            ))
        })
    }
    /// The message of `commit`, which a `fetch` brought in. Only reads.
    fn message(&self, root: PathBuf, commit: String) -> BoxFuture<'_, Result<String>> {
        let _ = (root, commit);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this forge reads no commits",
            ))
        })
    }
    /// Pushes `commit` to `refs/heads/<branch>` on `remote`, never forced
    /// and without hooks. Refused (`Conflict`) unless the remote branch is
    /// at `expect` now (`None`: it does not exist yet).
    fn push(
        &self,
        root: PathBuf,
        remote: String,
        commit: String,
        branch: String,
        expect: Option<String>,
    ) -> BoxFuture<'_, Result<()>>;
    /// `gh pr create` from a pushed branch, in the repository the remote's
    /// URL names (`PrInfo::repo`).
    fn create(&self, root: PathBuf, draft: PrDraft) -> BoxFuture<'_, Result<PrInfo>>;
    /// The open pull request from `branch` of the repository `remote`'s
    /// URL names (not from a fork), if there is one: what a `create` that
    /// failed or timed out after GitHub opened it left behind.
    fn find(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
    ) -> BoxFuture<'_, Result<Option<PrInfo>>>;
    /// `gh pr view`: state and checks of pull request `number` of `repo`
    /// (`HOST/OWNER/REPO`, as `create` answered).
    fn view(&self, root: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<PrStatus>>;
    /// The failed steps' log of workflow run `run` of `repo`: its last 200
    /// lines, at most 32 KiB.
    fn failed_log(&self, root: PathBuf, repo: String, run: u64) -> BoxFuture<'_, Result<String>>;
    /// Open issues of the repository `remote`'s URL names, newest first,
    /// 30 at most; with `label`, only those that have it. Only reads.
    fn issues(
        &self,
        root: PathBuf,
        remote: String,
        label: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<IssueSummary>>>;
    /// Open pull requests of that repository that the signed-in person
    /// opened (`--author @me`), 30 at most, with their checks. Only reads:
    /// event schedules look at them (ADR 0017).
    fn my_pulls(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<Vec<MyPull>>>;
    /// Issue `number` of that repository: its body, then its latest
    /// comments, 15 KiB of text at most. Only reads.
    fn issue(&self, root: PathBuf, remote: String, number: u64) -> BoxFuture<'_, Result<Issue>>;
    /// `git clone` of `url` into `dest`, a folder this call makes (`Conflict`
    /// when something is there already). Runs the person's own git and
    /// sign-in, but no hook, no submodule and no transport other than https
    /// and ssh. Emits `projects.clone_progress` for `id` through `sink`.
    /// When git fails or `cancel` fires it ends git and removes `dest`.
    fn clone_repo(
        &self,
        id: CloneId,
        url: String,
        dest: PathBuf,
        sink: EventSink,
        cancel: CloneCancel,
    ) -> BoxFuture<'_, Result<()>>;
}

/// Stops a running clone (`projects.clone_cancel`); clones share one flag.
#[derive(Debug, Clone)]
pub struct CloneCancel(Arc<tokio::sync::watch::Sender<bool>>);

impl Default for CloneCancel {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::watch::channel(false).0))
    }
}

impl CloneCancel {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Resolves once `cancel` was called.
    pub async fn cancelled(&self) {
        let mut seen = self.0.subscribe();
        // The sender lives in `self`, so this waits until it is set.
        let _ = seen.wait_for(|set| *set).await;
    }
}

impl Forge for Unavailable {
    fn status(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<GhStatus>> {
        self.later()
    }
    fn fetch(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<String>> {
        self.later()
    }
    fn push(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn create(&self, _: PathBuf, _: PrDraft) -> BoxFuture<'_, Result<PrInfo>> {
        self.later()
    }
    fn find(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<Option<PrInfo>>> {
        self.later()
    }
    fn view(&self, _: PathBuf, _: String, _: u64) -> BoxFuture<'_, Result<PrStatus>> {
        self.later()
    }
    fn failed_log(&self, _: PathBuf, _: String, _: u64) -> BoxFuture<'_, Result<String>> {
        self.later()
    }
    fn issues(
        &self,
        _: PathBuf,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<IssueSummary>>> {
        self.later()
    }
    fn my_pulls(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Vec<MyPull>>> {
        self.later()
    }
    fn issue(&self, _: PathBuf, _: String, _: u64) -> BoxFuture<'_, Result<Issue>> {
        self.later()
    }
    fn clone_repo(
        &self,
        _: CloneId,
        _: String,
        _: PathBuf,
        _: EventSink,
        _: CloneCancel,
    ) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
}
