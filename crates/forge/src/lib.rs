//! Pushes and pull requests with the person's installed `gh`, `glab` and
//! `git` (`docs/specs/pr-flow.md`, ADR 0010, ADR 0045): the only place
//! Ovra starts processes that use the person's GitHub or GitLab login. The
//! remote's host picks the CLI (`kind.rs`); `gitlab.rs` is the GitLab twin
//! of each call. It never reads, copies or
//! passes on their credentials (no `gh` config file, keychain or token
//! variable is read), never calls GitHub's API itself and never passes
//! `--show-token`. Remotes are passed by name; URLs lose their user part
//! before they reach an error. It also clones repositories into new
//! projects (`clone.rs`), with the same care for credentials. Security
//! code: changes need an independent reviewer agent's verdict.
//! Contract: `ovra_services::Forge`; fake:
//! `ovra_services::fakes::MemoryForge`.

mod clone;
#[cfg(all(test, unix))]
mod clone_tests;
#[cfg(all(test, unix))]
mod fake;
mod github;
mod gitlab;
#[cfg(all(test, unix))]
mod gitlab_tests;
mod kind;
#[cfg(all(test, unix))]
mod merge_tests;
mod parse;
mod run;
#[cfg(all(test, unix))]
mod tests;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use ovra_services::protocol::pr::{
    ForgeKind, GhStatus, Issue, IssueSummary, Merged, PrComment, PrDraft, PrInfo, PrMerge,
    PrStatus, RepoFacts,
};
use ovra_services::protocol::projects::{CloneId, ProjectsEvent};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{BoxFuture, CloneCancel, EventSink, Forge, MyPull, Result};

use run::{GH_TIMEOUT, Programs, failed, run, run_remote};

/// Given to the git calls that update refs: no hook of the repository runs
/// (`reference-transaction` runs on every ref update, `pre-push` is also
/// skipped by `--no-verify`). `/dev/null` is no folder, so no hook is
/// found below it; Windows has no such file, so an empty folder of
/// Ovra's own stands in.
fn no_hooks() -> &'static str {
    #[cfg(windows)]
    {
        static ARG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        ARG.get_or_init(|| format!("core.hooksPath={}", empty_dir()))
    }
    #[cfg(not(windows))]
    {
        "core.hooksPath=/dev/null"
    }
}

#[cfg(windows)]
const TAG: &str = "forge";

/// An empty folder this process made in the user's temporary folder, else
/// `NUL` (a device in every folder, so no hook is found below it either,
/// though that is not verified on every Windows).
#[cfg(windows)]
fn empty_dir() -> String {
    static DIR: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let made = || {
        let base = std::env::temp_dir();
        let pid = std::process::id();
        // Made here, not found: one someone else made may hold hooks.
        (0..100).find_map(|n| {
            let dir = base.join(format!("ovra-no-hooks-{TAG}-{pid}-{n}"));
            std::fs::create_dir(&dir).ok()?;
            dir.into_os_string().into_string().ok()
        })
    };
    DIR.get_or_init(|| made().unwrap_or_else(|| "NUL".to_owned()))
        .clone()
}

/// The branches Ovra pushes, the only ones it deletes.
const OWN_BRANCHES: &str = "ovra/";

/// Numbers this process's fetches, for their private refs.
static FETCHES: AtomicU64 = AtomicU64::new(0);

/// The forge through the `gh`, `glab` and `git` on the person's `PATH`.
#[derive(Debug, Default)]
pub struct GhForge {
    /// Fixed programs for tests; `None` looks them up on every call.
    fixed: Option<Programs>,
    /// The forge each host was found to be, by its sign-in.
    kinds: Mutex<HashMap<String, Option<ForgeKind>>>,
}

impl GhForge {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg(all(test, unix))]
    fn with(programs: Programs) -> Self {
        Self {
            fixed: Some(programs),
            ..Self::default()
        }
    }

    fn programs(&self) -> Programs {
        self.fixed.clone().unwrap_or_else(Programs::find)
    }

    fn gh(&self) -> Result<PathBuf> {
        self.programs().gh.ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                "Install GitHub CLI (gh) and run `gh auth login` in a terminal",
            )
        })
    }

    fn git(&self) -> Result<PathBuf> {
        let git = self.programs().git;
        git.ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "git was not found"))
    }

    async fn gh_status(&self, root: &Path, remote: &str) -> Result<GhStatus> {
        parse::remote(remote)?;
        let programs = self.programs();
        let mut url = None;
        if let Some(git) = &programs.git {
            url = remote_url(git, root, remote).await?;
        }
        // The URL may hold a token: only its host and repository are kept.
        let url = url.as_deref().unwrap_or_default();
        let host = parse::host(url);
        if let Some(host) = &host
            && self.kind_of(root, host, true).await == Some(ForgeKind::Gitlab)
        {
            let mut status = self.glab_status(root, Some(host.clone())).await?;
            status.repo = parse::project(url);
            return Ok(status);
        }
        let repo = parse::repo(url);
        let Some(gh) = &programs.gh else {
            return Ok(GhStatus {
                host,
                repo,
                ..GhStatus::default()
            });
        };
        let version = run(gh, root, "gh --version", &["--version"], None, GH_TIMEOUT).await?;
        let mut status = GhStatus {
            installed: true,
            version: parse::gh_version(&version.stdout),
            ..GhStatus::default()
        };
        if let Some(host) = &host {
            let args = [
                "auth",
                "status",
                "--active",
                "--hostname",
                host,
                "--json",
                "hosts",
            ];
            let auth = run(gh, root, "gh auth status", &args, None, GH_TIMEOUT).await?;
            (status.login, status.signed_in) = parse::gh_auth(&auth.stdout, host);
        }
        status.host = host;
        status.repo = repo;
        Ok(status)
    }

    async fn fetch_branch(&self, root: &Path, remote: &str, branch: &str) -> Result<String> {
        parse::remote(remote)?;
        parse::branch(branch)?;
        let git = self.git()?;
        // A ref of this call's own: `FETCH_HEAD` is rewritten by any other
        // fetch in the repository (the person's, an editor's) meanwhile.
        let fetches = FETCHES.fetch_add(1, Ordering::Relaxed);
        let private = format!("refs/ovra/fetch/{}-{fetches}", std::process::id());
        let fetched = fetch_into(&git, root, remote, branch, &private).await;
        // Deleted however the fetch ended: a failed one may have written it.
        let args = ["-c", no_hooks(), "update-ref", "-d", &private];
        let deleted = run(&git, root, "git update-ref", &args, None, GH_TIMEOUT).await?;
        let head = fetched?;
        if !deleted.success {
            return Err(failed("git update-ref", &deleted));
        }
        Ok(head)
    }

    async fn push_commit(
        &self,
        root: &Path,
        remote: &str,
        commit: &str,
        branch: &str,
        expect: Option<&str>,
    ) -> Result<()> {
        parse::remote(remote)?;
        parse::object_id(commit)?;
        parse::branch(branch)?;
        let git = self.git()?;
        if let Some(old) = expect {
            parse::object_id(old)?;
            // With the lease below, a push that is not a fast-forward
            // would overwrite: refuse it before anything is sent.
            let args = ["merge-base", "--is-ancestor", old, commit];
            let ancestor = run(&git, root, "git merge-base", &args, None, GH_TIMEOUT).await?;
            match ancestor.code {
                Some(0) => {}
                Some(1) => {
                    return Err(ProtocolError::new(
                        ErrorCode::BadRequest,
                        "the commit does not build on the branch's last pushed commit",
                    ));
                }
                _ => return Err(failed("git merge-base", &ancestor)),
            }
        }
        // `refs/heads/<branch>:` with nothing after it: the branch must not
        // exist yet.
        let lease = format!(
            "--force-with-lease=refs/heads/{branch}:{}",
            expect.unwrap_or("")
        );
        let refspec = format!("{commit}:refs/heads/{branch}");
        let args = [
            "-c",
            no_hooks(),
            "push",
            "--no-verify",
            "--porcelain",
            &lease,
            remote,
            &refspec,
        ];
        let pushed = run_remote(&git, root, "git push", &args).await?;
        if pushed.success {
            return Ok(());
        }
        let rejected = pushed
            .stdout
            .lines()
            .any(|line| line.starts_with('!') && line.contains("[rejected]"));
        if rejected {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the remote branch changed since Ovra last pushed to it",
            ));
        }
        // The server answered and turned the push down (a hook, a rule):
        // a reason of its own, never a try again.
        if let Some(why) = turned_down(&pushed.stdout) {
            return Err(ProtocolError::new(ErrorCode::Internal, why));
        }
        Err(failed("git push", &pushed))
    }

    /// Deletes Ovra's own `branch` (under `ovra/`) on `remote`, only while
    /// it is at `expect`: a push of nothing with a lease, without hooks.
    async fn delete_remote_branch(
        &self,
        root: &Path,
        remote: &str,
        branch: &str,
        expect: &str,
    ) -> Result<()> {
        parse::remote(remote)?;
        parse::branch(branch)?;
        parse::object_id(expect)?;
        if !branch.starts_with(OWN_BRANCHES) {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "Ovra deletes only its own branches, under ovra/",
            ));
        }
        let git = self.git()?;
        let lease = format!("--force-with-lease=refs/heads/{branch}:{expect}");
        let refspec = format!(":refs/heads/{branch}");
        let args = [
            "-c",
            no_hooks(),
            "push",
            "--no-verify",
            "--porcelain",
            &lease,
            remote,
            &refspec,
        ];
        let pushed = run_remote(&git, root, "git push", &args).await?;
        if pushed.success {
            return Ok(());
        }
        if pushed.stdout.lines().any(|l| l.starts_with('!')) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the remote branch moved or is gone",
            ));
        }
        Err(failed("git push", &pushed))
    }

    async fn create_pr(&self, root: &Path, draft: &PrDraft) -> Result<PrInfo> {
        parse::remote(&draft.remote)?;
        parse::branch(&draft.base)?;
        parse::branch(&draft.branch)?;
        let gh = self.gh()?;
        let repo = self.remote_repo(root, &draft.remote).await?;
        let title = format!("--title={}", draft.title);
        let mut args = vec![
            "pr",
            "create",
            "--repo",
            &repo,
            "--base",
            &draft.base,
            "--head",
            &draft.branch,
        ];
        args.extend([title.as_str(), "--body-file", "-"]);
        if draft.draft {
            args.push("--draft");
        }
        let made = run(
            &gh,
            root,
            "gh pr create",
            &args,
            Some(&draft.body),
            GH_TIMEOUT,
        )
        .await?;
        if !made.success {
            return Err(failed("gh pr create", &made));
        }
        parse::created(&made.stdout, repo)
    }

    /// The repository `remote`'s URL names, `HOST/OWNER/REPO`. Named on
    /// every gh call: without it gh may pick another remote, such as
    /// `upstream`.
    async fn remote_repo(&self, root: &Path, remote: &str) -> Result<String> {
        let url = remote_url(&self.git()?, root, remote).await?;
        url.as_deref().and_then(parse::repo).ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::BadRequest,
                "the remote's URL names no repository on a host, such as github.com/owner/repo",
            )
        })
    }

    async fn find_pr(&self, root: &Path, remote: &str, branch: &str) -> Result<Option<PrInfo>> {
        parse::remote(remote)?;
        parse::branch(branch)?;
        let gh = self.gh()?;
        let repo = self.remote_repo(root, remote).await?;
        let args = [
            "pr",
            "list",
            "--repo",
            &repo,
            "--head",
            branch,
            "--state",
            "open",
            "--json",
            "number,url,isCrossRepository",
        ];
        let list = run(&gh, root, "gh pr list", &args, None, GH_TIMEOUT).await?;
        if !list.success {
            return Err(failed("gh pr list", &list));
        }
        parse::found(&list.stdout, repo)
    }

    async fn view_pr(&self, root: &Path, repo: &str, number: u64) -> Result<PrStatus> {
        parse::repo_name(repo)?;
        let gh = self.gh()?;
        let number = number.to_string();
        let fields =
            "state,isDraft,url,headRefOid,statusCheckRollup,reviewDecision,mergeStateStatus";
        let args = ["pr", "view", &number, "--repo", repo, "--json", fields];
        let view = run(&gh, root, "gh pr view", &args, None, GH_TIMEOUT).await?;
        if !view.success {
            return Err(failed("gh pr view", &view));
        }
        parse::pr_status(&view.stdout)
    }

    async fn run_log(&self, root: &Path, repo: &str, id: u64) -> Result<String> {
        parse::repo_name(repo)?;
        let gh = self.gh()?;
        let id = id.to_string();
        let args = ["run", "view", &id, "--repo", repo, "--log-failed"];
        let log = run(&gh, root, "gh run view", &args, None, GH_TIMEOUT).await?;
        if !log.success {
            return Err(failed("gh run view", &log));
        }
        // Scrubbed whole: a cut inside a URL would hide its `://`.
        Ok(parse::log_tail(&parse::scrub(&log.stdout)).to_owned())
    }

    async fn list_issues(
        &self,
        root: &Path,
        remote: &str,
        label: Option<&str>,
    ) -> Result<Vec<IssueSummary>> {
        parse::remote(remote)?;
        label.map(parse::label).transpose()?;
        let gh = self.gh()?;
        let repo = self.remote_repo(root, remote).await?;
        let label = label.map(|l| format!("--label={l}"));
        let mut args = vec![
            "issue", "list", "--repo", &repo, "--state", "open", "--limit", "30",
        ];
        args.extend(label.as_deref());
        args.extend(["--json", "number,title,url"]);
        let list = run(&gh, root, "gh issue list", &args, None, GH_TIMEOUT).await?;
        if !list.success {
            return Err(failed("gh issue list", &list));
        }
        parse::issues(&list.stdout)
    }

    async fn list_my_pulls(&self, root: &Path, remote: &str) -> Result<Vec<MyPull>> {
        parse::remote(remote)?;
        let gh = self.gh()?;
        let repo = self.remote_repo(root, remote).await?;
        let args = [
            "pr",
            "list",
            "--repo",
            &repo,
            "--author",
            "@me",
            "--state",
            "open",
            "--limit",
            "30",
            "--json",
            "number,headRefOid,statusCheckRollup",
        ];
        let list = run(&gh, root, "gh pr list", &args, None, GH_TIMEOUT).await?;
        if !list.success {
            return Err(failed("gh pr list", &list));
        }
        parse::my_pulls(&list.stdout, &repo)
    }

    async fn view_issue(&self, root: &Path, remote: &str, number: u64) -> Result<Issue> {
        parse::remote(remote)?;
        let gh = self.gh()?;
        let repo = self.remote_repo(root, remote).await?;
        let number = number.to_string();
        let args = [
            "issue",
            "view",
            &number,
            "--repo",
            &repo,
            "--json",
            "number,title,url,author,body,comments",
        ];
        let view = run(&gh, root, "gh issue view", &args, None, GH_TIMEOUT).await?;
        if !view.success {
            return Err(failed("gh issue view", &view));
        }
        parse::issue(&view.stdout)
    }
}

/// `remote`'s URL; `None` when git knows no such remote. It may hold a
/// token: callers keep only what `parse` takes from it.
async fn remote_url(git: &Path, root: &Path, remote: &str) -> Result<Option<String>> {
    let args = ["remote", "get-url", remote];
    let url = run(git, root, "git remote", &args, None, GH_TIMEOUT).await?;
    Ok(url.success.then_some(url.stdout))
}

/// The most branches `heads` reports, and the longest message `message`
/// returns.
const MAX_HEADS: usize = 500;
const MAX_MESSAGE: usize = 64 << 10;

/// `git ls-remote --heads <remote> refs/heads/<prefix>*`, as
/// `(branch, commit)`; lines that are not a branch and a full commit id
/// are left out.
async fn list_heads(
    git: &Path,
    root: &Path,
    remote: &str,
    prefix: &str,
) -> Result<Vec<(String, String)>> {
    parse::remote(remote)?;
    // A prefix is a branch name's first folders: `claude/`, never a pattern.
    let folders = prefix.strip_suffix('/').unwrap_or_default();
    parse::branch(folders)?;
    let pattern = format!("refs/heads/{prefix}*");
    let args = ["-c", no_hooks(), "ls-remote", "--heads", remote, &pattern];
    let listed = run_remote(git, root, "git ls-remote", &args).await?;
    if !listed.success {
        return Err(failed("git ls-remote", &listed));
    }
    Ok(listed
        .stdout
        .lines()
        .filter_map(|line| {
            let (commit, name) = line.split_once('\t')?;
            let branch = name.strip_prefix("refs/heads/")?;
            parse::object_id(commit).ok()?;
            parse::branch(branch).ok()?;
            branch
                .starts_with(prefix)
                .then(|| (branch.to_owned(), commit.to_owned()))
        })
        .take(MAX_HEADS)
        .collect())
}

/// Fetches `branch` of `remote` into the ref `into` and returns its commit.
async fn fetch_into(
    git: &Path,
    root: &Path,
    remote: &str,
    branch: &str,
    into: &str,
) -> Result<String> {
    let refspec = format!("+refs/heads/{branch}:{into}");
    let args = ["-c", no_hooks(), "fetch", remote, &refspec];
    let fetched = run_remote(git, root, "git fetch", &args).await?;
    if !fetched.success {
        if fetched.stderr.contains("couldn't find remote ref") {
            return Err(ProtocolError::new(
                ErrorCode::NotFound,
                "the remote has no branch of that name",
            ));
        }
        return Err(failed("git fetch", &fetched));
    }
    let commit = format!("{into}^{{commit}}");
    let args = ["rev-parse", "--verify", "--quiet", &commit];
    let head = run(git, root, "git rev-parse", &args, None, GH_TIMEOUT).await?;
    if !head.success {
        return Err(failed("git rev-parse", &head));
    }
    Ok(head.stdout.trim().to_owned())
}

impl Forge for GhForge {
    fn status(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<GhStatus>> {
        Box::pin(async move { self.gh_status(&root, &remote).await })
    }

    fn fetch(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
    ) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.fetch_branch(&root, &remote, &branch).await })
    }

    fn heads(
        &self,
        root: PathBuf,
        remote: String,
        prefix: String,
    ) -> BoxFuture<'_, Result<Vec<(String, String)>>> {
        Box::pin(async move { list_heads(&self.git()?, &root, &remote, &prefix).await })
    }

    fn message(&self, root: PathBuf, commit: String) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move {
            parse::object_id(&commit)?;
            let git = self.git()?;
            let args = ["show", "-s", "--no-show-signature", "--format=%B", &commit];
            let shown = run(&git, &root, "git show", &args, None, GH_TIMEOUT).await?;
            if !shown.success {
                return Err(failed("git show", &shown));
            }
            let mut text = shown.stdout;
            if text.len() > MAX_MESSAGE {
                let mut end = MAX_MESSAGE;
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                text.truncate(end);
            }
            Ok(text)
        })
    }

    fn repo(&self, root: PathBuf, repo: String) -> BoxFuture<'_, Result<RepoFacts>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_repo(&root, &repo).await,
                ForgeKind::Github => self.gh_repo(&root, &repo).await,
            }
        })
    }

    fn ready(&self, root: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_ready(&root, &repo, number).await,
                ForgeKind::Github => self.gh_ready(&root, &repo, number).await,
            }
        })
    }

    fn merge(
        &self,
        root: PathBuf,
        repo: String,
        number: u64,
        merge: PrMerge,
    ) -> BoxFuture<'_, Result<Merged>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_merge(&root, &repo, number, &merge).await,
                ForgeKind::Github => self.gh_merge(&root, &repo, number, &merge).await,
            }
        })
    }

    fn cancel_merge(&self, root: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_cancel_merge(&root, &repo, number).await,
                ForgeKind::Github => self.gh_cancel_merge(&root, &repo, number).await,
            }
        })
    }

    fn comments(
        &self,
        root: PathBuf,
        repo: String,
        number: u64,
    ) -> BoxFuture<'_, Result<Vec<PrComment>>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_comments(&root, &repo, number).await,
                ForgeKind::Github => self.gh_comments(&root, &repo, number).await,
            }
        })
    }

    fn reply(
        &self,
        root: PathBuf,
        repo: String,
        number: u64,
        to: String,
        body: String,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_reply(&root, &repo, number, &to, &body).await,
                ForgeKind::Github => self.gh_reply(&root, &repo, number, &to, &body).await,
            }
        })
    }

    fn delete_branch(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
        expect: String,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            self.delete_remote_branch(&root, &remote, &branch, &expect)
                .await
        })
    }

    fn push(
        &self,
        root: PathBuf,
        remote: String,
        commit: String,
        branch: String,
        expect: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            self.push_commit(&root, &remote, &commit, &branch, expect.as_deref())
                .await
        })
    }

    fn create(&self, root: PathBuf, draft: PrDraft) -> BoxFuture<'_, Result<PrInfo>> {
        Box::pin(async move {
            parse::branch(&draft.base)?;
            parse::branch(&draft.branch)?;
            match self.gitlab_project(&root, &draft.remote).await? {
                Some(project) => self.glab_create(&root, &project, &draft).await,
                None => self.create_pr(&root, &draft).await,
            }
        })
    }

    fn find(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
    ) -> BoxFuture<'_, Result<Option<PrInfo>>> {
        Box::pin(async move {
            parse::branch(&branch)?;
            match self.gitlab_project(&root, &remote).await? {
                Some(project) => self.glab_find(&root, &project, &branch).await,
                None => self.find_pr(&root, &remote, &branch).await,
            }
        })
    }

    fn view(&self, root: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<PrStatus>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_view(&root, &repo, number).await,
                ForgeKind::Github => self.view_pr(&root, &repo, number).await,
            }
        })
    }

    fn failed_log(&self, root: PathBuf, repo: String, run: u64) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move {
            match self.repo_kind(&root, &repo).await? {
                ForgeKind::Gitlab => self.glab_log(&root, &repo, run).await,
                ForgeKind::Github => self.run_log(&root, &repo, run).await,
            }
        })
    }

    fn issues(
        &self,
        root: PathBuf,
        remote: String,
        label: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<IssueSummary>>> {
        Box::pin(async move {
            self.github_only(&root, &remote).await?;
            self.list_issues(&root, &remote, label.as_deref()).await
        })
    }

    fn my_pulls(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<Vec<MyPull>>> {
        Box::pin(async move {
            self.github_only(&root, &remote).await?;
            self.list_my_pulls(&root, &remote).await
        })
    }

    fn issue(&self, root: PathBuf, remote: String, number: u64) -> BoxFuture<'_, Result<Issue>> {
        Box::pin(async move {
            self.github_only(&root, &remote).await?;
            self.view_issue(&root, &remote, number).await
        })
    }

    fn clone_repo(
        &self,
        id: CloneId,
        url: String,
        dest: PathBuf,
        sink: EventSink,
        cancel: CloneCancel,
    ) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let git = self.git()?;
            let progress = |stage, percent| {
                sink.emit(ProjectsEvent::CloneProgress { id, stage, percent });
            };
            clone::clone_repo(&git, &url, &dest, progress, &cancel).await
        })
    }
}

/// Why the server turned a push down, from `git push --porcelain`'s
/// `stdout`: its `[remote rejected]` line, scrubbed of credentials and cut
/// to its first 300 bytes (the server writes the reason).
fn turned_down(stdout: &str) -> Option<String> {
    let line = stdout
        .lines()
        .find(|line| line.starts_with('!') && line.contains("[remote rejected]"))?;
    let line = parse::scrub(line.trim());
    let mut end = line.len().min(300);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    Some(format!("the remote turned the push down: {}", &line[..end]))
}
