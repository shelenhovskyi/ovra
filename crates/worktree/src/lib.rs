//! Git worktrees for isolated sessions, working-tree snapshots for direct
//! mode (ADR 0005) and the diffs the review inbox shows.
//! Contract: `ovra_services::Worktrees`; fake:
//! `ovra_services::fakes::MemoryWorktrees`.
//!
//! Everything goes through the `git` command line. Reading the working tree
//! (snapshots, diffs) and restoring files use a temporary index, so HEAD,
//! the real index and the stash only change in `commit`.

mod branches;
mod built;
mod copies;
mod diff;
#[cfg(test)]
mod direct;
mod files;
mod git;
mod gitfiles;
mod include;
mod pick;
mod private;
mod repo;
#[cfg(test)]
mod tests;
#[cfg(unix)]
mod tracked;
mod usage;
mod xcode;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ovra_services::path::RelPath;
use ovra_services::protocol::git::Hunk;
use ovra_services::protocol::orchestration::DiskUsage;
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{
    BoxFuture, BranchMerge, CommitAuthor, Delta, GitFiles, Included, IncludedFile, Merged, Picked,
    Resolve, Result, Taken, TreeFile, WorktreeInfo, Worktrees,
};

use crate::git::Git;
pub use crate::repo::GitRepo;

/// Keeps snapshots reachable, so `git gc` does not prune a baseline or the
/// base of a worktree while a session needs it; its reflog lists them all.
const SNAPSHOT_REF: &str = "refs/ovra/snapshot";

/// Why Ovra's worktrees are locked, as `git worktree list` shows it.
const LOCK_REASON: &str = "Ovra agent session";

/// Snapshots this young are kept by `prune_snapshots` whatever the core
/// says: a worker's snapshot is taken before its review item exists.
const KEEP_YOUNG: Duration = Duration::from_secs(10 * 60);

/// Worktrees through the `git` command line.
#[derive(Debug, Default)]
pub struct GitWorktrees {
    /// Held while the snapshot ref changes, so a prune never drops a
    /// snapshot taken while it rewrites the reflog.
    snapshot_ref: Arc<Mutex<()>>,
}

impl GitWorktrees {
    pub fn new() -> Self {
        Self::default()
    }
}

fn hold(lock: &Mutex<()>) -> MutexGuard<'_, ()> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> BoxFuture<'static, Result<T>> {
    Box::pin(async move {
        tokio::task::spawn_blocking(work)
            .await
            .unwrap_or_else(|e| Err(git::internal(e)))
    })
}

/// The last snapshot of each folder: taken again with the same tree and
/// HEAD, it is the same snapshot. Only while `prune_snapshots` keeps it
/// as young.
struct LastSnapshot {
    tree: String,
    parent: Option<String>,
    id: String,
    taken: Instant,
}

fn last_snapshots() -> MutexGuard<'static, HashMap<PathBuf, LastSnapshot>> {
    static LAST: OnceLock<Mutex<HashMap<PathBuf, LastSnapshot>>> = OnceLock::new();
    LAST.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

fn snapshot(dir: &Path, snapshot_ref: &Mutex<()>) -> Result<String> {
    let tree = git::working_tree(dir)?;
    let parent = git::head(dir)?;
    if let Some(last) = last_snapshots().get(dir)
        && last.tree == tree
        && last.parent == parent
        && last.taken.elapsed() < KEEP_YOUNG / 2
    {
        return Ok(last.id.clone());
    }
    let taken = Instant::now();
    let mut commit = Git::new(dir, "commit-tree").arg("--no-gpg-sign").arg(&tree);
    if let Some(parent) = &parent {
        commit = commit.args(["-p", parent]);
    }
    // A fixed identity: snapshots are Ovra's, and work without a configured
    // user.
    let id = commit
        .args(["-m", "Ovra snapshot"])
        .env("GIT_AUTHOR_NAME", "Ovra")
        .env("GIT_AUTHOR_EMAIL", "ovra@localhost")
        .env("GIT_COMMITTER_NAME", "Ovra")
        .env("GIT_COMMITTER_EMAIL", "ovra@localhost")
        .text()?;
    let _held = hold(snapshot_ref);
    log_snapshot(dir, &id)?;
    git::known_snapshot(dir, &id, &tree);
    last_snapshots().insert(
        dir.to_path_buf(),
        LastSnapshot {
            tree,
            parent,
            id: id.clone(),
            taken,
        },
    );
    Ok(id)
}

fn log_snapshot(dir: &Path, id: &str) -> Result<()> {
    Git::new(dir, "update-ref")
        .args(["--create-reflog", "-m", "ovra: snapshot", SNAPSHOT_REF, id])
        .run()
        .map(|_| ())
}

/// Rewrites the snapshot reflog with only the snapshots in `keep` and the
/// young ones, oldest first; the rest become unreachable for `git gc`.
fn prune_snapshots(root: &Path, keep: &[String], snapshot_ref: &Mutex<()>) -> Result<()> {
    let _held = hold(snapshot_ref);
    // `<id> <committer time>`, newest first; nothing to do without the ref.
    let Some(log) = Git::new(root, "log")
        .args(["--walk-reflogs", "--format=%H %ct", SNAPSHOT_REF, "--"])
        .try_text()?
    else {
        return Ok(());
    };
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let young_since = now.saturating_sub(KEEP_YOUNG.as_secs());
    let mut kept: Vec<&str> = Vec::new();
    let mut dropped = false;
    for line in log.lines() {
        let Some((id, time)) = line.split_once(' ') else {
            continue;
        };
        let young = time.parse::<u64>().is_ok_and(|t| t >= young_since);
        if (young || keep.iter().any(|k| k == id)) && !kept.contains(&id) {
            kept.push(id);
        } else {
            dropped = true;
        }
    }
    if !dropped {
        return Ok(());
    }
    // Deleting the ref deletes its reflog too.
    Git::new(root, "update-ref")
        .args(["-d", SNAPSHOT_REF])
        .run()?;
    for id in kept.iter().rev() {
        log_snapshot(root, id)?;
    }
    Ok(())
}

fn create(root: &Path, dir: &Path, branch: &str, base: &str) -> Result<WorktreeInfo> {
    #[cfg(unix)]
    return create_with(root, dir, branch, base, include::clone);
    #[cfg(not(unix))]
    create_with(root, dir, branch, base)
}

/// [`create`], cloning tracked files with `clone`.
fn create_with(
    root: &Path,
    dir: &Path,
    branch: &str,
    base: &str,
    #[cfg(unix)] clone: include::Clone,
) -> Result<WorktreeInfo> {
    let conflict = |what: String| Err(ProtocolError::new(ErrorCode::Conflict, what));
    if dir.exists() {
        return conflict(format!("{} already exists", dir.display()));
    }
    if !copies::no_links_below(root, dir) {
        return conflict(format!("{} is behind a link", dir.display()));
    }
    let base = git::commit_id(root, base)?;
    let existing = Git::new(root, "rev-parse")
        .args(["--verify", "--quiet"])
        .arg(format!("refs/heads/{branch}"))
        .try_text()?;
    if existing.is_some() {
        return conflict(format!("branch {branch} already exists"));
    }
    // Where the volume clones, tracked files come from the main checkout.
    #[cfg(unix)]
    let cloning = tracked::prepare(root, dir, clone)?;
    #[cfg(not(unix))]
    let cloning = false;
    // Locked for its whole life, so `git worktree prune` (also run by
    // `git gc`) keeps it while its folder is out of reach, and a plain
    // `git worktree remove` refuses it.
    let mut add =
        Git::new(root, "worktree").args(["add", "--quiet", "--lock", "--reason", LOCK_REASON]);
    if cloning {
        add = add.arg("--no-checkout");
    }
    let added = add.args(["-b", branch]).arg(dir).arg(&base).run();
    if let Err(e) = added {
        // Only the empty folder `prepare` made.
        let _ = std::fs::remove_dir(dir);
        return Err(e);
    }
    #[cfg(unix)]
    if cloning {
        if let Err(e) = tracked::fill(root, dir, &base, clone) {
            let _ = remove(root, dir, &[]);
            let _ = Git::new(root, "branch").args(["-D", "--", branch]).output();
            return Err(e);
        }
        // A failing hook keeps the worktree, as `git worktree add` does.
        tracked::post_checkout(dir, &base)?;
    }
    Ok(WorktreeInfo {
        path: dir.to_path_buf(),
        branch: branch.to_owned(),
        base,
    })
}

/// Ignored files outside ignored folders: hand-made files such as `.env`
/// that no snapshot holds. Ignored folders (`target/`, `node_modules/`) are
/// build output and may go. A folder that only holds ignored files
/// (`config/` with a `.env`) is not an ignored folder: `matching` names
/// its files.
fn ignored_files(dir: &Path) -> Result<Vec<String>> {
    let out = Git::new(dir, "status")
        .args(["--porcelain=v1", "-z", "--ignored=matching"])
        .args(["--untracked-files=normal"])
        .run()?;
    Ok(git::fields(&out)
        .filter_map(|f| f.strip_prefix("!! ").map(str::to_owned))
        .filter(|path| !path.ends_with('/'))
        .collect())
}

/// Whether the file at `path` in `dir` is still the one Ovra copied in: a
/// regular file of the same size and content, or one in a folder Ovra
/// cloned, which is build output like an ignored folder's.
fn unchanged(dir: &Path, path: &str, included: &[IncludedFile]) -> bool {
    let in_folder = |c: &IncludedFile| c.path.ends_with('/') && path.starts_with(&c.path);
    if included.iter().any(in_folder) {
        return true;
    }
    let Some(copied) = included.iter().find(|c| c.path == path) else {
        return false;
    };
    let path = dir.join(path);
    let same_size = std::fs::symlink_metadata(&path)
        .is_ok_and(|meta| meta.is_file() && meta.len() == copied.bytes);
    // Never through a link or into a FIFO swapped in since the look.
    #[cfg(unix)]
    let file = {
        use rustix::fs::{Mode, OFlags};
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
        rustix::fs::open(&path, flags, Mode::empty())
            .map(std::fs::File::from)
            .map_err(std::io::Error::from)
    };
    #[cfg(not(unix))]
    let file = std::fs::File::open(&path);
    same_size
        && file
            .and_then(|mut file| include::hash(&mut file))
            .is_ok_and(|hash| hash == copied.hash)
}

fn remove(root: &Path, dir: &Path, included: &[IncludedFile]) -> Result<()> {
    if dir.exists() {
        let mut ignored = ignored_files(dir)?;
        ignored.retain(|path| !unchanged(dir, path, included));
        if !ignored.is_empty() {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!(
                    "the worktree holds ignored files no snapshot keeps: {}",
                    ignored.join(", ")
                ),
            ));
        }
    }
    let Some(repo) = repository(root, dir)? else {
        // Neither the project's folder nor the copy is there: nothing of
        // the copy is left that git could reach.
        return Ok(());
    };
    if let Some(derived) = xcode::derived_data() {
        xcode::drop_derived(dir, &derived);
    }
    git::forget(dir);
    // The session is over: its uncommitted files go, its branch stays. The
    // second `--force` removes the lock, also when the folder is gone.
    let removed = Git::new(&repo, "worktree")
        .args(["remove", "--force", "--force"])
        .arg(dir)
        .run();
    if dir.exists() {
        removed?;
    } else {
        // Unknown to git as well, or just removed: drop what is left.
        Git::new(&repo, "worktree").arg("prune").run()?;
    }
    Ok(())
}

/// Where git runs to remove the copy at `dir` of the project at `root`:
/// the project's folder, or, once that folder is gone (a project that was
/// itself a worktree of another repository, then removed), the repository
/// the copy belongs to. `None` when neither is on disk; an error when the
/// copy is there but git cannot tell its repository.
fn repository(root: &Path, dir: &Path) -> Result<Option<PathBuf>> {
    if root.is_dir() {
        return Ok(Some(root.to_owned()));
    }
    if !dir.exists() {
        return Ok(None);
    }
    git::dirs(dir).map(|dirs| Some(dirs.common))
}

/// `git worktree lock`, replacing an earlier lock's reason (the one
/// [`create`] gives) with `reason`.
fn lock(root: &Path, dir: &Path, reason: &str) -> Result<()> {
    let locking = || {
        Git::new(root, "worktree")
            .args(["lock", "--reason", reason, "--"])
            .arg(dir)
            .env("LC_ALL", "C")
            .output()
    };
    let mut out = locking()?;
    if !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("already locked") {
        unlock(root, dir)?;
        out = locking()?;
    }
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    Err(git::internal(format!(
        "git worktree lock: {}",
        stderr.trim()
    )))
}

fn unlock(root: &Path, dir: &Path) -> Result<()> {
    let out = Git::new(root, "worktree")
        .args(["unlock", "--"])
        .arg(dir)
        .env("LC_ALL", "C")
        .output()?;
    let stderr = String::from_utf8_lossy(&out.stderr);
    if out.status.success() || stderr.contains("is not locked") {
        return Ok(());
    }
    Err(git::internal(format!(
        "git worktree unlock: {}",
        stderr.trim()
    )))
}

/// See [`Worktrees::reuse`]. The worktree's `.git` file and git folder are
/// out of the setup's reach (both are read-only in its sandbox); HEAD is
/// still checked to be `from` before anything moves, so that no other
/// branch is reset or renamed. Reset first, rename last: a failed reset
/// leaves the copy's branch as it was, for its removal.
fn reuse(root: &Path, dir: &Path, from: &str, branch: &str, base: &str) -> Result<()> {
    let base = git::commit_id(root, base)?;
    let existing = Git::new(root, "rev-parse")
        .args(["--verify", "--quiet"])
        .arg(format!("refs/heads/{branch}"))
        .try_text()?;
    if existing.is_some() {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("branch {branch} already exists"),
        ));
    }
    let head = Git::new(dir, "symbolic-ref")
        .args(["--quiet", "HEAD"])
        .try_text()?;
    if head.as_deref() != Some(format!("refs/heads/{from}").as_str()) {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("{} is not on branch {from}", dir.display()),
        ));
    }
    let was = git::head(dir)?;
    Git::without_hooks(dir, "reset")
        .args(["--hard", "--quiet", &base])
        .run()?;
    let renamed = Git::without_hooks(root, "branch")
        .args(["--quiet", "-m", from, branch])
        .run();
    if renamed.is_err()
        && let Some(was) = was
    {
        // Back where it was, so its branch still holds nothing new and
        // goes when the copy is discarded.
        let _ = Git::without_hooks(dir, "reset")
            .args(["--hard", "--quiet", &was])
            .run();
    }
    renamed.map(|_| ())
}

fn rename_branch(root: &Path, dir: &Path, from: &str, to: &str) -> Result<()> {
    let conflict = |why: String| ProtocolError::new(ErrorCode::Conflict, why);
    let head = Git::new(dir, "symbolic-ref")
        .args(["--quiet", "HEAD"])
        .try_text()?;
    if head.as_deref() != Some(format!("refs/heads/{from}").as_str()) {
        return Err(conflict(format!(
            "{} is not on branch {from}",
            dir.display()
        )));
    }
    let exists = |name: &str| {
        Git::new(root, "rev-parse")
            .args(["--verify", "--quiet"])
            .arg(format!("refs/heads/{name}"))
            .try_text()
            .map(|t| t.is_some())
    };
    if exists(to)? {
        return Err(conflict(format!("branch {to} already exists")));
    }
    // Pushed once: its name is known elsewhere, so it stays.
    let upstream = Git::new(root, "config")
        .args(["--get"])
        .arg(format!("branch.{from}.remote"))
        .try_text()?;
    let tracked = Git::new(root, "for-each-ref")
        .args(["--format=%(refname)", "refs/remotes/"])
        .text()?
        .lines()
        .any(|r| r.ends_with(&format!("/{from}")));
    if upstream.is_some() || tracked {
        return Err(conflict(format!("branch {from} was pushed")));
    }
    Git::without_hooks(root, "branch")
        .args(["--quiet", "-m", from, to])
        .run()
        .map(|_| ())
}

fn take(tree: &str, into: &Path, paths: &[RelPath], snapshot_ref: &Mutex<()>) -> Result<Taken> {
    let undo = snapshot(into, snapshot_ref)?;
    let skipped = files::take(tree, into, paths)?;
    let after = snapshot(into, snapshot_ref)?;
    Ok(Taken {
        undo,
        after,
        skipped,
    })
}

fn delete_branch(root: &Path, branch: &str, base: &str) -> Result<()> {
    let Some(tip) = Git::new(root, "rev-parse")
        .args(["--verify", "--quiet"])
        .arg(format!("refs/heads/{branch}^{{commit}}"))
        .try_text()?
    else {
        return Ok(());
    };
    let base = git::commit_id(root, base)?;
    let mut ahead = Git::new(root, "rev-list").args(["--max-count=1", &tip, "--not", &base]);
    if let Some(head) = git::head(root)? {
        ahead = ahead.arg(head);
    }
    if !ahead.text()?.is_empty() {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("branch {branch} has commits that are not in HEAD"),
        ));
    }
    Git::new(root, "branch")
        .args(["--quiet", "-D", "--", branch])
        .run()
        .map(|_| ())
}

impl Worktrees for GitWorktrees {
    fn snapshot(&self, dir: PathBuf) -> BoxFuture<'_, Result<String>> {
        let snapshot_ref = Arc::clone(&self.snapshot_ref);
        blocking(move || snapshot(&dir, &snapshot_ref))
    }

    fn create(
        &self,
        root: PathBuf,
        dir: PathBuf,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<WorktreeInfo>> {
        blocking(move || create(&root, &dir, &branch, &base))
    }

    fn changes(&self, dir: PathBuf, base: String) -> BoxFuture<'_, Result<Vec<Delta>>> {
        blocking(move || diff::changes(&dir, &base))
    }

    fn diff(&self, dir: PathBuf, from: String, to: String) -> BoxFuture<'_, Result<Vec<Delta>>> {
        blocking(move || diff::diff(&dir, &from, &to))
    }

    fn patch(
        &self,
        dir: PathBuf,
        base: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<String>> {
        blocking(move || diff::patch(&dir, &base, &paths))
    }

    fn patches(
        &self,
        dir: PathBuf,
        from: String,
        to: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<BTreeMap<String, String>>> {
        blocking(move || diff::patches(&dir, &from, &to, &paths))
    }

    fn look(&self, dir: PathBuf) -> BoxFuture<'_, Result<String>> {
        blocking(move || {
            if !dir.is_dir() {
                return Err(ProtocolError::new(
                    ErrorCode::NotFound,
                    "the folder is gone",
                ));
            }
            git::working_tree(&dir)
        })
    }

    fn read(
        &self,
        dir: PathBuf,
        tree: String,
        path: RelPath,
        max: u64,
    ) -> BoxFuture<'_, Result<Option<TreeFile>>> {
        blocking(move || files::read(&dir, &tree, &path, max))
    }

    fn git_files(&self, dir: PathBuf) -> BoxFuture<'_, Result<GitFiles>> {
        blocking(move || gitfiles::git_files(&dir))
    }

    fn restore(
        &self,
        dir: PathBuf,
        base: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || files::restore(&dir, &base, &paths))
    }

    fn revert_hunk(
        &self,
        dir: PathBuf,
        base: String,
        path: RelPath,
        hunk: Hunk,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || repo::revert_hunk(&dir, &base, &path, &hunk))
    }

    fn apply(
        &self,
        tree: String,
        base: String,
        into: PathBuf,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        blocking(move || files::apply(&tree, &base, &into, &paths))
    }

    fn commit(
        &self,
        dir: PathBuf,
        paths: Vec<RelPath>,
        message: String,
    ) -> BoxFuture<'_, Result<String>> {
        blocking(move || files::commit(&dir, &paths, &message))
    }

    fn remove(
        &self,
        root: PathBuf,
        dir: PathBuf,
        included: Vec<IncludedFile>,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || remove(&root, &dir, &included))
    }

    fn merge(
        &self,
        root: PathBuf,
        base: String,
        mine: String,
        main: String,
    ) -> BoxFuture<'_, Result<Merged>> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let guard = pick::StopOnDrop(stop.clone());
        let work = blocking(move || pick::merge(&root, &base, &mine, &main, &stop));
        Box::pin(async move {
            let _stops_when_dropped = guard;
            work.await
        })
    }

    fn pick(
        &self,
        root: PathBuf,
        base: String,
        start: String,
        reviewed: String,
        message: String,
        author: Option<CommitAuthor>,
    ) -> BoxFuture<'_, Result<Picked>> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let guard = pick::StopOnDrop(stop.clone());
        let work = blocking(move || {
            let author = author.as_ref();
            pick::pick(&root, &base, &start, &reviewed, &message, author, &stop)
        });
        Box::pin(async move {
            let _stops_when_dropped = guard;
            work.await
        })
    }

    fn merge_branches(
        &self,
        root: PathBuf,
        into: String,
        from: String,
        message: String,
    ) -> BoxFuture<'_, Result<BranchMerge>> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let guard = pick::StopOnDrop(stop.clone());
        let work = blocking(move || branches::merge(&root, &into, &from, &message, &stop));
        Box::pin(async move {
            let _stops_when_dropped = guard;
            work.await
        })
    }

    fn commit_resolved(&self, root: PathBuf, resolve: Resolve) -> BoxFuture<'_, Result<String>> {
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let guard = pick::StopOnDrop(stop.clone());
        let work = blocking(move || branches::commit_resolved(&root, &resolve, &stop));
        Box::pin(async move {
            let _stops_when_dropped = guard;
            work.await
        })
    }

    fn advance(
        &self,
        root: PathBuf,
        branch: String,
        old: String,
        new: String,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || branches::advance(&root, &branch, &old, &new))
    }

    fn include(&self, root: PathBuf, dir: PathBuf) -> BoxFuture<'_, Result<Included>> {
        blocking(move || include::include(&root, &dir))
    }

    fn usage(&self, dir: PathBuf, budget: Duration) -> BoxFuture<'_, Result<DiskUsage>> {
        blocking(move || Ok(usage::usage(&dir, budget)))
    }

    fn copies_dir(&self, root: PathBuf) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        blocking(move || copies::copies_dir(&root))
    }

    fn drop_built(
        &self,
        dir: PathBuf,
        included: Vec<IncludedFile>,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        blocking(move || built::drop_built(&dir, &included))
    }

    fn lock(&self, root: PathBuf, dir: PathBuf, reason: String) -> BoxFuture<'_, Result<()>> {
        blocking(move || lock(&root, &dir, &reason))
    }

    fn unlock(&self, root: PathBuf, dir: PathBuf) -> BoxFuture<'_, Result<()>> {
        blocking(move || unlock(&root, &dir))
    }

    fn reuse(
        &self,
        root: PathBuf,
        dir: PathBuf,
        from: String,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || reuse(&root, &dir, &from, &branch, &base))
    }

    fn rename_branch(
        &self,
        root: PathBuf,
        dir: PathBuf,
        from: String,
        to: String,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || rename_branch(&root, &dir, &from, &to))
    }

    // Windows keeps the default (unavailable) until it is asked there.
    #[cfg(unix)]
    fn free_space(&self, dir: PathBuf) -> BoxFuture<'_, Result<u64>> {
        blocking(move || usage::free_space(&dir))
    }

    fn take(
        &self,
        tree: String,
        into: PathBuf,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Taken>> {
        let snapshot_ref = Arc::clone(&self.snapshot_ref);
        blocking(move || take(&tree, &into, &paths, &snapshot_ref))
    }

    fn delete_branch(
        &self,
        root: PathBuf,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<()>> {
        blocking(move || delete_branch(&root, &branch, &base))
    }

    fn prune_snapshots(&self, root: PathBuf, keep: Vec<String>) -> BoxFuture<'_, Result<()>> {
        let snapshot_ref = Arc::clone(&self.snapshot_ref);
        blocking(move || prune_snapshots(&root, &keep, &snapshot_ref))
    }
}
