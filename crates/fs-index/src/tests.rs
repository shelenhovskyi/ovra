use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use ovra_core::Core;
use ovra_services::protocol::Event;
use ovra_services::protocol::fs::{FileBody, FsEvent};
use tempfile::TempDir;
use tokio::sync::broadcast;

use super::*;

fn rel(path: &str) -> RelPath {
    RelPath::parse(path).expect("valid path")
}

fn put(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("has parent")).expect("mkdir");
    fs::write(path, text).expect("write");
}

/// Runs git with a config that does not depend on the machine.
fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .expect("git runs");
    assert!(status.success(), "git {args:?}");
}

fn dir() -> TempDir {
    tempfile::tempdir().expect("temp dir")
}

async fn list(fs: &FsIndex, root: &Path, path: &str) -> Result<DirListing> {
    fs.list_dir(root.to_path_buf(), rel(path)).await
}

fn code<T: std::fmt::Debug>(result: Result<T>) -> ErrorCode {
    result.expect_err("should fail").code
}

#[tokio::test]
async fn lists_with_gitignore_and_git_status() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    // No line-ending conversion, so the statuses match on Windows too.
    put(root, ".gitattributes", "* -text\n");
    put(root, ".gitignore", "target/\n*.log\n");
    put(root, "src/main.rs", "fn main() {}\n");
    put(root, "src/lib.rs", "\n");
    put(root, "src/util.rs", "\n");
    put(root, "src/module-10.rs", "\n");
    put(root, "src/module-2.rs", "\n");
    put(root, "old/gone.txt", "bye\n");
    put(root, "README.md", "# hi\n");
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    put(root, "src/main.rs", "fn main() { changed() }\n");
    put(root, "src/staged.rs", "\n");
    git(root, &["add", "src/staged.rs"]);
    git(root, &["mv", "src/util.rs", "src/helpers.rs"]);
    fs::remove_file(root.join("src/lib.rs")).expect("rm");
    fs::remove_file(root.join("old/gone.txt")).expect("rm");
    fs::remove_dir(root.join("old")).expect("rmdir");
    put(root, "target/debug/app", "bin");
    put(root, "debug.log", "x");
    put(root, "notes/todo.md", "- a\n");

    let fs = FsIndex::new();
    insta::assert_json_snapshot!("root", list(&fs, root, "").await.expect("root"));
    insta::assert_json_snapshot!("src", list(&fs, root, "src").await.expect("src"));
    // Everything inside an untracked directory is untracked.
    insta::assert_json_snapshot!("notes", list(&fs, root, "notes").await.expect("notes"));
    // A directory that only holds deleted files still lists them.
    insta::assert_json_snapshot!("old", list(&fs, root, "old").await.expect("old"));
}

/// Git never looks inside a submodule an agent may have changed: running
/// status there would run that repository's config.
#[tokio::test]
async fn a_changed_submodule_has_no_status() {
    let tmp = dir();
    let root = tmp.path();
    let sub = root.join("sub");
    put(&sub, "x.txt", "x\n");
    git(&sub, &["init", "-q"]);
    git(&sub, &["add", "."]);
    git(&sub, &["commit", "-qm", "sub"]);
    put(root, "a.txt", "a\n");
    git(root, &["init", "-q"]);
    git(root, &["add", "a.txt", "sub"]);
    git(root, &["commit", "-qm", "init"]);
    put(&sub, "x.txt", "changed\n");
    put(root, "a.txt", "changed\n");

    let listing = list(&FsIndex::new(), root, "").await.expect("root");
    let git: Vec<_> = listing
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.git))
        .collect();
    assert_eq!(
        git,
        [
            (".git", None),
            ("sub", None),
            (
                "a.txt",
                Some(ovra_services::protocol::fs::GitStatus::Modified)
            )
        ]
    );
}

#[tokio::test]
async fn placeholders_stay_unmarked_in_a_project_folder_git_does_not_track() {
    let tmp = dir();
    git(tmp.path(), &["init", "-q"]);
    put(tmp.path(), "app/CLAUDE.md", "");
    put(tmp.path(), "app/a.txt", "a\n");
    let listing = list(&FsIndex::new(), &tmp.path().join("app"), "")
        .await
        .expect("list");
    let git: Vec<_> = listing
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.git))
        .collect();
    let untracked = Some(ovra_services::protocol::fs::GitStatus::Untracked);
    assert_eq!(git, [("a.txt", untracked), ("CLAUDE.md", None)]);
}

#[tokio::test]
async fn gitignore_applies_outside_git_and_project_may_be_a_repo_subfolder() {
    let tmp = dir();
    put(tmp.path(), "plain/.gitignore", "*.tmp\n");
    put(tmp.path(), "plain/a.tmp", "");
    put(tmp.path(), "plain/b.txt", "");
    let fs = FsIndex::new();
    let plain = list(&fs, &tmp.path().join("plain"), "")
        .await
        .expect("list");
    let flags: Vec<_> = plain
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.ignored, e.git))
        .collect();
    assert_eq!(
        flags,
        [
            (".gitignore", false, None),
            ("a.tmp", true, None),
            ("b.txt", false, None)
        ]
    );

    // A folder that ignores all of itself, as the attachments folder does.
    put(tmp.path(), "own/.cache/.gitignore", "# made by a tool\n*\n");
    put(tmp.path(), "own/.cache/shot.png", "");
    put(tmp.path(), "own/kept/.gitignore", "*.log\n");
    // Keeps its own .gitignore in git, so git does not ignore the folder.
    put(tmp.path(), "own/logs/.gitignore", "*\n!.gitignore\n");
    let own = list(&fs, &tmp.path().join("own"), "").await.expect("list");
    let flags: Vec<_> = own
        .entries
        .iter()
        .map(|e| (e.name.as_str(), e.ignored))
        .collect();
    assert_eq!(flags, [(".cache", true), ("kept", false), ("logs", false)]);

    git(tmp.path(), &["init", "-q"]);
    put(tmp.path(), "repo/app/new.txt", "");
    let sub = list(&fs, &tmp.path().join("repo"), "").await.expect("list");
    assert_eq!(sub.entries[0].name, "app");
    assert_eq!(
        sub.entries[0].git,
        Some(ovra_services::protocol::fs::GitStatus::Untracked)
    );
}

#[tokio::test]
async fn missing_and_wrong_kind() {
    let tmp = dir();
    put(tmp.path(), "file.txt", "x");
    let fs = FsIndex::new();
    assert_eq!(
        code(list(&fs, tmp.path(), "nope").await),
        ErrorCode::NotFound
    );
    assert_eq!(
        code(list(&fs, tmp.path(), "file.txt").await),
        ErrorCode::BadRequest
    );
    let read = fs.read_file(tmp.path().to_path_buf(), rel("nope")).await;
    assert_eq!(code(read), ErrorCode::NotFound);
    let write = fs.write_file(
        tmp.path().to_path_buf(),
        rel("file.txt/x"),
        "y".into(),
        None,
    );
    assert_eq!(code(write.await), ErrorCode::NotFound);
}

/// A device reports no size and may never end: neither read takes it.
#[cfg(unix)]
#[tokio::test]
async fn only_plain_files_are_read() {
    let fs = FsIndex::new();
    let dev = std::path::PathBuf::from("/dev");
    let read = fs.read_file(dev.clone(), rel("zero")).await;
    assert_eq!(code(read), ErrorCode::BadRequest);
    let part = fs.read_part(dev, rel("zero"), 0, 4).await;
    assert_eq!(code(part), ErrorCode::BadRequest);
}

/// A `.git` file that sends git to a repository in a folder of the project
/// is not followed: that repository, and its config, may be an agent's.
#[tokio::test]
async fn no_status_from_a_repository_inside_the_project() {
    let tmp = dir();
    let root = tmp.path();
    fs::create_dir(root.join("inner")).expect("mkdir");
    git(&root.join("inner"), &["init", "-q"]);
    put(root, ".git", "gitdir: inner/.git\n");
    put(root, "a.txt", "a\n");
    let listing = list(&FsIndex::new(), root, "").await.expect("root");
    let git: Vec<_> = listing.entries.iter().map(|e| e.git).collect();
    assert_eq!(git, [None, None, None]);
}

/// A file monitor configured in the repository never runs: it is a program
/// of the repository's choosing.
#[cfg(unix)]
#[tokio::test]
async fn git_status_runs_no_file_monitor() {
    use std::os::unix::fs::PermissionsExt;
    let outside = dir();
    let marker = outside.path().join("ran");
    let hook = outside.path().join("monitor.sh");
    let script = format!("#!/bin/sh\ntouch '{}'\nexit 1\n", marker.display());
    fs::write(&hook, script).expect("write");
    fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).expect("chmod");
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    let hook = hook.to_string_lossy();
    git(root, &["config", "core.fsmonitor", &hook]);
    put(root, "a.txt", "a\n");

    let listing = list(&FsIndex::new(), root, "").await.expect("root");
    let a = listing.entries.iter().find(|e| e.name == "a.txt");
    assert_eq!(
        a.and_then(|e| e.git),
        Some(ovra_services::protocol::fs::GitStatus::Untracked)
    );
    assert!(!marker.exists(), "the file monitor ran");
}

#[cfg(unix)]
#[tokio::test]
async fn symlinks_do_not_leave_the_root() {
    use std::os::unix::fs::symlink;
    let outside = dir();
    put(outside.path(), "secret.txt", "s");
    let tmp = dir();
    let root = tmp.path();
    put(root, "inside.txt", "i");
    symlink(outside.path(), root.join("out")).expect("symlink");
    symlink(outside.path().join("secret.txt"), root.join("secret")).expect("symlink");
    symlink(outside.path().join("new.txt"), root.join("dangling")).expect("symlink");
    symlink("inside.txt", root.join("alias")).expect("symlink");

    let fs = FsIndex::new();
    let r = |p: &str| (root.to_path_buf(), rel(p));
    assert_eq!(code(list(&fs, root, "out").await), ErrorCode::Forbidden);
    let (a, b) = r("secret");
    assert_eq!(code(fs.read_file(a, b).await), ErrorCode::Forbidden);
    for path in ["out/new.txt", "out/deep/new.txt", "secret", "dangling"] {
        let (a, b) = r(path);
        let written = fs.write_file(a, b, "x".into(), None).await;
        assert_eq!(code(written), ErrorCode::Forbidden, "{path}");
    }
    assert!(!outside.path().join("new.txt").exists());
    assert!(!outside.path().join("deep").exists());

    let link = list(&fs, root, "").await.expect("list");
    let alias_kind = link
        .entries
        .iter()
        .find(|e| e.name == "alias")
        .map(|e| e.kind);
    assert_eq!(
        alias_kind,
        Some(ovra_services::protocol::fs::EntryKind::Symlink)
    );

    let (a, b) = r("alias");
    let alias = fs.read_file(a, b).await.expect("inside link");
    assert_eq!(alias.body, FileBody::Text { text: "i".into() });
}

#[cfg(unix)]
#[tokio::test]
async fn stay_inside_follows_links_and_missing_parts() {
    use std::os::unix::fs::symlink;
    let outside = dir();
    let tmp = dir();
    let root = tmp.path();
    put(root, "src/a.rs", "a");
    symlink(outside.path(), root.join("out")).expect("symlink");
    symlink("src", root.join("alias")).expect("symlink");
    let fs = FsIndex::new();
    let check =
        |paths: &[&str]| fs.stay_inside(root.to_path_buf(), paths.iter().map(|p| rel(p)).collect());
    assert!(
        check(&["", "src/a.rs", "alias/a.rs", "src/new/b.rs"])
            .await
            .expect("check")
    );
    for path in ["out", "out/x", "out/deep/x"] {
        assert!(!check(&["src/a.rs", path]).await.expect("check"), "{path}");
    }
}

#[tokio::test]
async fn reads_text_binary_and_large_files() {
    let tmp = dir();
    let root = tmp.path();
    put(root, "a.txt", "hello");
    fs::write(root.join("dot.png"), [0x89, b'P', b'N', b'G', 0, 1]).expect("write");
    fs::File::create(root.join("big.bin"))
        .and_then(|f| f.set_len(files::MAX_FILE_BYTES + 1))
        .expect("big file");
    let fs = FsIndex::new();
    let read = |p: &str| fs.read_file(root.to_path_buf(), rel(p));

    let text = read("a.txt").await.expect("text");
    assert_eq!(
        (text.size, text.body),
        (
            5,
            FileBody::Text {
                text: "hello".into()
            }
        )
    );
    let png = read("dot.png").await.expect("png").body;
    let expected = FileBody::Binary {
        mime: "image/png".into(),
        base64: "iVBORwAB".into(),
    };
    assert_eq!(png, expected);
    assert_eq!(read("big.bin").await.expect("big").body, FileBody::TooLarge);
    assert_eq!(code(read("").await), ErrorCode::BadRequest);
}

#[tokio::test]
async fn reads_a_file_in_parts() {
    let tmp = dir();
    let root = tmp.path();
    put(root, "v.mp4", "0123456789");
    let fs = FsIndex::new();
    let part = |offset: u64| fs.read_part(root.to_path_buf(), rel("v.mp4"), offset, 4);
    assert_eq!(part(0).await.expect("first"), (b"0123".to_vec(), 10));
    assert_eq!(part(8).await.expect("last"), (b"89".to_vec(), 10));
    assert_eq!(part(20).await.expect("past the end"), (Vec::new(), 10));
    let folder = fs.read_part(root.to_path_buf(), rel(""), 0, 4).await;
    assert_eq!(code(folder), ErrorCode::BadRequest);
}

#[tokio::test]
async fn writes_with_mtime_conflict_check() {
    let tmp = dir();
    let root = tmp.path().to_path_buf();
    let fs = FsIndex::new();
    let write =
        |p: &str, text: &str, mtime| fs.write_file(root.clone(), rel(p), text.into(), mtime);

    let created = write("new/deep/file.txt", "one", None)
        .await
        .expect("create");
    let read = fs
        .read_file(root.clone(), rel("new/deep/file.txt"))
        .await
        .expect("read");
    assert_eq!(read.mtime_ms, created);
    assert_eq!(read.body, FileBody::Text { text: "one".into() });

    let stale = created.saturating_sub(10_000);
    assert_eq!(
        code(write("new/deep/file.txt", "two", Some(stale)).await),
        ErrorCode::Conflict
    );
    write("new/deep/file.txt", "two", Some(created))
        .await
        .expect("matching mtime");
    assert_eq!(
        fs::read_to_string(root.join("new/deep/file.txt")).expect("read"),
        "two"
    );
    assert_eq!(code(write("new", "x", None).await), ErrorCode::BadRequest);

    let names: Vec<_> = fs::read_dir(root.join("new/deep"))
        .expect("ls")
        .map(|e| e.expect("entry").file_name())
        .collect();
    assert_eq!(names, ["file.txt"], "no temp files left behind");
}

#[cfg(unix)]
#[tokio::test]
async fn write_keeps_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = dir();
    put(tmp.path(), "run.sh", "#!/bin/sh\n");
    let script = tmp.path().join("run.sh");
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).expect("chmod");
    FsIndex::new()
        .write_file(
            tmp.path().to_path_buf(),
            rel("run.sh"),
            "#!/bin/sh\necho\n".into(),
            None,
        )
        .await
        .expect("write");
    let mode = fs::metadata(&script).expect("meta").permissions().mode();
    assert_eq!(mode & 0o777, 0o755);
}

/// Waits for the next `fs.*` event, failing after a generous timeout.
async fn next_fs(rx: &mut broadcast::Receiver<Event>) -> FsEvent {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("an event in time")
            .expect("channel open");
        if let Event::Fs(e) = event {
            return e;
        }
    }
}

/// Collects changed paths until `want` was seen.
async fn changed_until(rx: &mut broadcast::Receiver<Event>, want: &str) -> Vec<String> {
    let mut seen = Vec::new();
    while !seen.iter().any(|p| p == want) {
        if let FsEvent::Changed { paths, .. } = next_fs(rx).await {
            seen.extend(paths);
        }
    }
    seen
}

/// Waits until the watcher of `project` finished its initial walk.
async fn ready(rx: &mut broadcast::Receiver<Event>, project: &str) {
    loop {
        if let FsEvent::FilesChanged {
            project: p,
            version: 1,
            ..
        } = next_fs(rx).await
            && p.0 == project
        {
            return;
        }
    }
}

#[tokio::test]
async fn watcher_reports_changes_in_new_dirs_and_skips_ignored() {
    let tmp = dir();
    let root = tmp.path();
    put(root, ".gitignore", "build/\n");
    put(root, "build/out.o", "");
    put(root, "src/a.rs", "");
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let fs = FsIndex::new();
    fs.watch(ProjectId("p".into()), root.to_path_buf(), core.sink())
        .expect("watch");
    ready(&mut rx, "p").await;

    put(root, "build/later.o", "");
    put(root, "src/a.rs", "changed");
    let seen = changed_until(&mut rx, "src/a.rs").await;
    assert!(!seen.iter().any(|p| p.starts_with("build/")), "{seen:?}");

    fs::create_dir(root.join("fresh")).expect("mkdir");
    let seen = changed_until(&mut rx, "fresh").await;
    assert!(seen.contains(&"fresh".to_owned()));
    put(root, "fresh/inner.txt", "x");
    changed_until(&mut rx, "fresh/inner.txt").await;

    // Writes through the service are atomic and report only the real path.
    fs.write_file(root.to_path_buf(), rel("src/b.rs"), "b".into(), None)
        .await
        .expect("write");
    let seen = changed_until(&mut rx, "src/b.rs").await;
    assert!(
        !seen.iter().any(|p| p.ends_with(files::TMP_SUFFIX)),
        "{seen:?}"
    );
}

#[tokio::test]
async fn watcher_reports_git_changes_and_stops_on_unwatch() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    put(root, "a.txt", "one");
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let fs = FsIndex::fast();
    let p1 = ProjectId("p1".into());
    fs.watch(p1.clone(), root.to_path_buf(), core.sink())
        .expect("watch");
    ready(&mut rx, "p1").await;
    // Wait for the first status so the change below is a change.
    first_status(&fs, root);

    put(root, "a.txt", "two");
    while next_fs(&mut rx).await
        != (FsEvent::GitChanged {
            project: p1.clone(),
        })
    {}
    let listed = list(&fs, root, "").await.expect("list");
    let a = listed
        .entries
        .iter()
        .find(|e| e.name == "a.txt")
        .expect("a.txt");
    assert_eq!(
        a.git,
        Some(ovra_services::protocol::fs::GitStatus::Modified)
    );

    // After unwatch, only the other project's change arrives.
    fs.unwatch(&p1);
    let other = dir();
    fs.watch(
        ProjectId("p2".into()),
        other.path().to_path_buf(),
        core.sink(),
    )
    .expect("watch");
    ready(&mut rx, "p2").await;
    put(root, "a.txt", "three");
    put(other.path(), "b.txt", "b");
    loop {
        match next_fs(&mut rx).await {
            FsEvent::Changed { project, paths } if project.0 == "p2" => {
                assert_eq!(paths, ["b.txt"]);
                break;
            }
            FsEvent::Changed { project, .. }
            | FsEvent::GitChanged { project }
            | FsEvent::FilesChanged { project, .. }
            | FsEvent::WatchLimited { project, .. } => {
                assert_ne!(project, p1, "event after unwatch");
            }
        }
    }
}

/// Waits for the watcher's first `git status` of `root`.
fn first_status(fs: &FsIndex, root: &Path) {
    let git = fs.watched(&root.to_path_buf(), |w| Arc::clone(&w.git));
    git.expect("watched").current();
}

/// A project just opened lists at once; its git status follows with
/// `fs.git_changed`, after which listings carry it.
#[test]
fn a_listing_does_not_wait_for_the_first_git_status() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    put(root, "a.txt", "one");
    let cache = watch::GitCache::new(git::Repo::discover(&resolve::root(root).expect("root")));
    assert_eq!(cache.now_or_later(), None);
    assert_eq!(cache.runs.load(std::sync::atomic::Ordering::Relaxed), 0);
    assert!(cache.first_run(), "a listing went out without status");
    let status = cache.now_or_later().expect("status after the first run");
    let listed = listing::list(root, &RelPath::root(), Some(&status)).expect("list");
    let a = listed.entries.iter().find(|e| e.name == "a.txt");
    assert_eq!(
        a.and_then(|e| e.git),
        Some(ovra_services::protocol::fs::GitStatus::Untracked)
    );

    // Nobody listed early: no event for the first run.
    let quiet = watch::GitCache::new(git::Repo::discover(&resolve::root(root).expect("root")));
    assert!(!quiet.first_run());
}

/// The refresher tells clients that listed without status to list again.
#[tokio::test]
async fn the_first_git_status_is_announced_to_early_listings() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    let cache = Arc::new(watch::GitCache::new(git::Repo::discover(
        &resolve::root(root).expect("root"),
    )));
    assert_eq!(cache.now_or_later(), None);
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let project = ProjectId("p".into());
    let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let _refresh = watch::spawn_git_refresher(
        project.clone(),
        core.sink(),
        Arc::clone(&cache),
        stopped,
        watch::Timing::default(),
    )
    .expect("spawn");
    assert_eq!(next_fs(&mut rx).await, FsEvent::GitChanged { project });
    assert!(cache.now_or_later().is_some());
}

/// "Set up git" in a watched folder: the tree gets status without a restart,
/// also before the first commit.
#[tokio::test]
async fn watcher_finds_a_repository_set_up_after_it_started() {
    let tmp = dir();
    let root = tmp.path();
    put(root, "a.txt", "one");
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let fs = FsIndex::fast();
    let p = ProjectId("p".into());
    fs.watch(p.clone(), root.to_path_buf(), core.sink())
        .expect("watch");
    ready(&mut rx, "p").await;
    let listed = list(&fs, root, "").await.expect("list");
    assert_eq!(listed.entries[0].git, None);

    git(root, &["init", "-q"]);
    while next_fs(&mut rx).await != (FsEvent::GitChanged { project: p.clone() }) {}
    let listed = list(&fs, root, "").await.expect("list");
    let a = listed
        .entries
        .iter()
        .find(|e| e.name == "a.txt")
        .expect("a.txt");
    assert_eq!(
        a.git,
        Some(ovra_services::protocol::fs::GitStatus::Untracked)
    );

    // Its status then stays fresh, as in a repository found at the start.
    put(root, "b.txt", "two");
    git(root, &["add", "b.txt"]);
    while next_fs(&mut rx).await != (FsEvent::GitChanged { project: p.clone() }) {}
    let listed = list(&fs, root, "").await.expect("list");
    let b = listed
        .entries
        .iter()
        .find(|e| e.name == "b.txt")
        .expect("b.txt");
    assert_eq!(b.git, Some(ovra_services::protocol::fs::GitStatus::Added));
}

/// `git status` reads the tree: a batch of reads alone must not ask for the
/// next status run, or the refresher never stops.
#[test]
fn reads_alone_change_nothing() {
    use notify::EventKind;
    use notify::event::{AccessKind, AccessMode, DataChange, ModifyKind};
    let event = |kind| Ok(notify::Event::new(kind).add_path("/p/a.txt".into()));
    let reads = vec![
        event(EventKind::Access(AccessKind::Open(AccessMode::Any))),
        event(EventKind::Access(AccessKind::Close(AccessMode::Read))),
    ];
    assert!(watch::changes(reads).is_empty());
    let write = EventKind::Modify(ModifyKind::Data(DataChange::Content));
    let mixed = vec![event(EventKind::Access(AccessKind::Read)), event(write)];
    let kinds: Vec<_> = watch::changes(mixed).into_iter().map(|e| e.kind).collect();
    assert_eq!(kinds, [write]);
}

#[tokio::test]
async fn git_refresher_folds_a_burst_of_changes_into_one_status_run() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    put(root, "a.txt", "one");
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    let cache = Arc::new(watch::GitCache::new(git::Repo::discover(
        &resolve::root(root).expect("root"),
    )));
    cache.current();
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let project = ProjectId("p".into());
    let timing = watch::Timing {
        git_quiet: Duration::from_millis(50),
        ..Default::default()
    };
    let stopped = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let refresh = watch::spawn_git_refresher(
        project.clone(),
        core.sink(),
        Arc::clone(&cache),
        stopped,
        timing,
    )
    .expect("spawn");

    // An agent writing many files: every batch of file events asks for a
    // refresh, faster than the quiet period.
    put(root, "a.txt", "two");
    for _ in 0..50 {
        refresh.send(()).expect("send");
    }
    while next_fs(&mut rx).await
        != (FsEvent::GitChanged {
            project: project.clone(),
        })
    {}
    // One run to prime the cache, one for the whole burst.
    assert_eq!(cache.runs.load(std::sync::atomic::Ordering::Relaxed), 2);
}

#[test]
fn staging_counts_as_a_git_change_though_the_tree_looks_the_same() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    put(root, "a.txt", "one");
    git(root, &["add", "."]);
    git(root, &["commit", "-qm", "init"]);
    put(root, "a.txt", "two");
    let cache = watch::GitCache::new(git::Repo::discover(&resolve::root(root).expect("root")));
    let before = cache.current();
    assert!(!cache.refresh(), "nothing happened yet");
    git(root, &["add", "a.txt"]);
    assert!(cache.refresh(), "the index changed");
    assert_eq!(cache.current(), before, "the tree's statuses did not");
}

#[tokio::test]
async fn lists_all_files_that_are_not_ignored() {
    let tmp = dir();
    let root = tmp.path();
    git(root, &["init", "-q"]);
    put(root, ".gitignore", "target/\n");
    put(root, "target/out", "");
    put(root, "src/b.rs", "");
    put(root, "src/a.rs", "");
    put(root, "README.md", "");
    let fs = FsIndex::new();
    let page = |offset, limit| fs.list_files(root.to_path_buf(), offset, limit);
    let all = page(0, 100).await.expect("list");
    assert_eq!(
        all.paths,
        [".gitignore", "README.md", "src/a.rs", "src/b.rs"]
    );
    let second = page(1, 2).await.expect("page");
    assert_eq!(
        (second.paths, second.total),
        (vec!["README.md".to_owned(), "src/a.rs".to_owned()], 4)
    );
}

#[tokio::test]
async fn watcher_keeps_the_file_list_fresh() {
    let tmp = dir();
    let root = tmp.path();
    put(root, ".gitignore", "*.log\n");
    put(root, "src/a.rs", "");
    put(root, "src/deep/b.rs", "");
    put(root, "src-old.rs", "");
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let fs = FsIndex::fast();
    let project = ProjectId("p".into());
    fs.watch(project.clone(), root.to_path_buf(), core.sink())
        .expect("watch");
    ready(&mut rx, "p").await;
    let listed = || fs.list_files(root.to_path_buf(), 0, 100);
    let before = listed().await.expect("list");
    assert_eq!(
        before.paths,
        [".gitignore", "src-old.rs", "src/a.rs", "src/deep/b.rs"]
    );

    let mut next_change = async || loop {
        if let FsEvent::FilesChanged {
            added,
            removed,
            version,
            ..
        } = next_fs(&mut rx).await
        {
            return (added, removed, version);
        }
    };
    put(root, "new/c.rs", "");
    put(root, "debug.log", "");
    let (added, removed, version) = next_change().await;
    assert_eq!((added, removed), (vec!["new/c.rs".to_owned()], vec![]));
    assert!(version > before.version);

    fs::remove_dir_all(root.join("src")).expect("rm");
    let (added, removed, _) = next_change().await;
    assert_eq!(
        (added, removed),
        (
            vec![],
            vec!["src/a.rs".to_owned(), "src/deep/b.rs".to_owned()]
        )
    );
    let after = listed().await.expect("list");
    assert_eq!(after.paths, [".gitignore", "new/c.rs", "src-old.rs"]);
}

#[tokio::test]
async fn file_list_pages_through_a_watched_project() {
    let tmp = dir();
    let root = tmp.path();
    for d in 0..10 {
        fs::create_dir(root.join(format!("d{d}"))).expect("mkdir");
        for f in 0..50 {
            fs::write(root.join(format!("d{d}/f{f}")), "").expect("write");
        }
    }
    let fs = FsIndex::new();
    let core = Core::new("t");
    let mut rx = core.subscribe();
    fs.watch(ProjectId("p".into()), root.to_path_buf(), core.sink())
        .expect("watch");
    ready(&mut rx, "p").await;
    let mut all = Vec::new();
    let mut version = None;
    while all.len() < 500 {
        let offset = u32::try_from(all.len()).expect("fits");
        let page = fs.list_files(root.to_path_buf(), offset, 200);
        let page = page.await.expect("page");
        assert_eq!(page.total, 500);
        assert_eq!(*version.get_or_insert(page.version), page.version);
        all.extend(page.paths);
    }
    assert!(all.is_sorted());
    assert_eq!(all.len(), 500);
}

#[tokio::test]
async fn saving_a_file_deleted_on_disk_is_a_conflict() {
    let tmp = dir();
    let root = tmp.path().to_path_buf();
    let fs = FsIndex::new();
    let mtime = fs.write_file(root.clone(), rel("a.txt"), "one".into(), None);
    let mtime = mtime.await.expect("create");
    fs::rename(root.join("a.txt"), root.join("b.txt")).expect("rename");

    let saved = fs.write_file(root.clone(), rel("a.txt"), "two".into(), Some(mtime));
    let err = saved.await.expect_err("conflict");
    assert_eq!(
        (err.code, err.message.as_str()),
        (ErrorCode::Conflict, "a.txt was deleted on disk")
    );
    assert!(!root.join("a.txt").exists(), "not recreated");
}

#[tokio::test]
async fn a_listed_directory_reports_changes_before_indexing_ends() {
    let tmp = dir();
    let root = tmp.path();
    for d in 0..20 {
        put(root, &format!("bulk{d}/f.txt"), "");
    }
    put(root, "src/a.rs", "");
    let core = Core::new("test");
    let mut rx = core.subscribe();
    let fs = FsIndex::new();
    fs.watch(ProjectId("p".into()), root.to_path_buf(), core.sink())
        .expect("watch");
    // No waiting for the walk: listing `src` watches it right away.
    list(&fs, root, "src").await.expect("list");
    put(root, "src/a.rs", "changed");
    changed_until(&mut rx, "src/a.rs").await;
}

/// Changed paths and the latest `fs.watch_limited` count, gathered from
/// events in whatever order they come.
#[derive(Default)]
#[cfg(not(target_os = "macos"))]
struct Seen {
    paths: Vec<String>,
    unwatched: Option<u32>,
}

#[cfg(not(target_os = "macos"))]
impl Seen {
    async fn until(&mut self, rx: &mut broadcast::Receiver<Event>, done: impl Fn(&Self) -> bool) {
        while !done(self) {
            match next_fs(rx).await {
                FsEvent::Changed { paths, .. } => self.paths.extend(paths),
                FsEvent::WatchLimited { unwatched, .. } => self.unwatched = Some(unwatched),
                _ => {}
            }
        }
    }

    fn has(&self, path: &str) -> bool {
        self.paths.iter().any(|p| p == path)
    }
}

/// Acts out a full inotify limit: only `watch_limit` directories get a
/// watch, and the rest are rescanned every few milliseconds.
#[cfg(not(target_os = "macos"))]
fn limited(watch_limit: usize) -> FsIndex {
    FsIndex {
        timing: Timing {
            poll: Duration::from_millis(20),
            watch_limit,
            ..Timing::default()
        },
        ..FsIndex::default()
    }
}

// macOS has one recursive watch, so no per-directory limit.
#[cfg(not(target_os = "macos"))]
#[tokio::test]
async fn directories_beyond_the_watch_limit_are_polled() {
    let tmp = dir();
    let root = tmp.path();
    put(root, ".gitignore", "build/\n");
    put(root, "a/one.txt", "");
    put(root, "b/two.txt", "");
    put(root, "c/three.txt", "");
    put(root, "build/out.o", "");
    let core = Core::new("test");
    let mut rx = core.subscribe();
    // Only the root gets a watch (whatever order the walk takes), so `a`,
    // `b` and `c` are polled; ignored `build` is not.
    let fs = limited(1);
    let project = ProjectId("p".into());
    fs.watch(project.clone(), root.to_path_buf(), core.sink())
        .expect("watch");
    ready(&mut rx, "p").await;
    let mut seen = Seen::default();
    seen.until(&mut rx, |s| s.unwatched.is_some()).await;
    assert_eq!(seen.unwatched, Some(3));

    // A client that lists the root later hears the count again.
    seen.unwatched = None;
    list(&fs, root, "").await.expect("list");
    seen.until(&mut rx, |s| s.unwatched.is_some()).await;
    assert_eq!(seen.unwatched, Some(3));

    // Edits, new files and new directories in polled directories surface,
    // and ignored ones still do not.
    put(root, "c/three.txt", "edited");
    put(root, "b/new.txt", "");
    fs::create_dir(root.join("c/sub")).expect("mkdir");
    put(root, "c/build/x.o", "");
    seen.until(&mut rx, |s| {
        s.has("c/three.txt") && s.has("b/new.txt") && s.has("c/sub") && s.unwatched == Some(4)
    })
    .await;
    put(root, "c/sub/deep.txt", "");
    seen.until(&mut rx, |s| s.has("c/sub/deep.txt")).await;
    assert!(
        !seen.paths.iter().any(|p| p.contains("build/")),
        "{:?}",
        seen.paths
    );
    let files = fs
        .list_files(root.to_path_buf(), 0, 100)
        .await
        .expect("list");
    assert!(files.paths.contains(&"b/new.txt".to_owned()), "{files:?}");

    // A polled directory that is removed is forgotten, with all below it.
    fs::remove_dir_all(root.join("c")).expect("rm");
    seen.until(&mut rx, |s| s.has("c") && s.unwatched == Some(2))
        .await;

    // Once the limit is raised, the rest gets a watch and clients hear so.
    fs.watched(&root.to_path_buf(), |w| {
        w.dirs
            .watch_budget
            .store(usize::MAX, std::sync::atomic::Ordering::SeqCst);
    });
    seen.until(&mut rx, |s| s.unwatched == Some(0)).await;
}
