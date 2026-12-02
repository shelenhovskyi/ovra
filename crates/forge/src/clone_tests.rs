//! `clone_repo` against a fake `git` script and, for what git itself
//! refuses, the real one.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use ovra_core::protocol::ErrorCode;
use ovra_core::protocol::projects::CloneStage;
use ovra_core::services::CloneCancel;

use crate::clone::clone_repo;
use crate::parse::clone_url;

fn ok<T, E: std::fmt::Debug>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|e| panic!("{e:?}"))
}

/// A folder with an executable `git` running `body` after it records its
/// arguments (one per line) in `argv` and its environment in `env`. The
/// clone's destination is its last argument, `$dest`.
struct Fake {
    dir: tempfile::TempDir,
}

impl Fake {
    fn new(body: &str) -> Self {
        let dir = ok(tempfile::tempdir());
        let script = format!(
            "#!/bin/sh\nd=$(dirname \"$0\")\nprintf '%s\\n' \"$@\" > \"$d/argv\"\n\
             env > \"$d/env\"\nfor dest; do :; done\n{body}\n"
        );
        let git = dir.path().join("git");
        ok(std::fs::write(&git, script));
        ok(std::fs::set_permissions(
            &git,
            std::fs::Permissions::from_mode(0o755),
        ));
        ok(std::fs::create_dir(dir.path().join("in")));
        Self { dir }
    }

    fn git(&self) -> PathBuf {
        self.dir.path().join("git")
    }

    fn dest(&self) -> PathBuf {
        self.dir.path().join("in").join("r")
    }

    fn read(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.path().join(name)).unwrap_or_default()
    }

    async fn clone(&self, url: &str) -> (Result<(), ErrorCode>, Vec<(CloneStage, u8)>) {
        let mut seen = Vec::new();
        let cancel = CloneCancel::default();
        let progress = |stage, percent| seen.push((stage, percent));
        let done = clone_repo(&self.git(), url, &self.dest(), progress, &cancel).await;
        (done.map_err(|e| e.code), seen)
    }
}

#[test]
fn only_https_and_ssh_addresses_that_cannot_read_as_options_are_taken() {
    for (url, host) in [
        ("https://github.com/o/r", "github.com"),
        ("https://github.com/o/r.git", "github.com"),
        ("https://git.example.com:8443/team/r.git", "git.example.com"),
        ("ssh://git@github.com/o/r.git", "github.com"),
        ("ssh://h.example:2222/srv/r.git", "h.example"),
        ("git@github.com:o/r.git", "github.com"),
        ("me.x@10.0.0.2:/srv/git/r", "10.0.0.2"),
    ] {
        assert_eq!(clone_url(url).ok().as_deref(), Some(host), "{url}");
    }
    for url in [
        "",
        "github.com/o/r",
        "/home/ada/r",
        "../r",
        "file:///home/ada/r",
        "ext::sh -c touch% /tmp/pwned",
        "ext::sh",
        "fd::3",
        "http://github.com/o/r",
        "git://github.com/o/r",
        "https://t0ken@github.com/o/r",
        "https://user:pass@github.com/o/r",
        "https://github.com",
        "https://github.com/",
        "https://-oProxyCommand=x/r",
        "https://github.com:x/o/r",
        "https://github.com/o/r?x=1",
        "https://github.com/o r",
        "https://github.com/o\\r",
        "ssh://-oProxyCommand=touch%20x/r",
        "ssh://-o@h.example/r",
        "-u@h.example:r",
        "git@-oProxyCommand=x:r",
        "git@h.example:-r",
        "git@h.example:",
        "h.example:o/r",
        "C:\\repos\\r",
        "--upload-pack=touch x",
        "https://github.com/o/r\n",
    ] {
        assert!(clone_url(url).is_err(), "{url:?}");
    }
    let long = format!("https://h.example/{}", "a".repeat(2048));
    assert!(clone_url(&long).is_err());
}

#[tokio::test]
async fn a_clone_runs_git_without_hooks_submodules_or_other_transports() {
    let fake = Fake::new(
        "printf 'Cloning into r...\\nremote: Receiving objects: 99%%\\r' >&2\n\
         printf 'Receiving objects:  40%% (4/10)\\rReceiving objects: 100%% (10/10), done.\\n' >&2\n\
         echo hi > \"$dest/README.md\"\nprintf 'Updating files: 100%% (1/1), done.\\n' >&2\n",
    );
    let (done, seen) = fake.clone("https://github.com/o/r.git").await;
    assert_eq!(done, Ok(()));
    assert_eq!(
        seen,
        [
            (CloneStage::Connecting, 0),
            (CloneStage::Receiving, 40),
            (CloneStage::Receiving, 100),
            (CloneStage::CheckingOut, 100),
        ]
    );
    assert!(fake.dest().join("README.md").is_file());
    let argv = fake
        .read("argv")
        .replace(&*fake.dest().to_string_lossy(), "<dest>");
    insta::assert_snapshot!(argv);
    let env = fake.read("env");
    for line in [
        "GIT_ALLOW_PROTOCOL=https:ssh",
        "GIT_TERMINAL_PROMPT=0",
        "GH_PROMPT_DISABLED=1",
    ] {
        assert!(env.lines().any(|l| l == line), "{line}");
    }
}

#[tokio::test]
async fn a_failed_clone_removes_its_folder_and_says_why() {
    let fake = Fake::new(
        "mkdir \"$dest/.git\"\necho x > \"$dest/.git/HEAD\"\n\
         echo 'remote: Repository not found.' >&2\n\
         echo \"fatal: repository 'https://t0ken@github.com/o/r/' not found\" >&2\nexit 128",
    );
    let (done, _) = fake.clone("https://github.com/o/r").await;
    assert_eq!(done, Err(ErrorCode::NotFound));
    assert!(!fake.dest().exists());
}

#[tokio::test]
async fn a_folder_that_is_there_is_left_alone() {
    let fake = Fake::new("echo ran > \"$(dirname \"$0\")/ran\"");
    ok(std::fs::create_dir(fake.dest()));
    let mine = fake.dest().join("mine.txt");
    ok(std::fs::write(&mine, "keep"));
    let (done, seen) = fake.clone("https://github.com/o/r").await;
    assert_eq!(done, Err(ErrorCode::Conflict));
    assert!(seen.is_empty());
    assert_eq!(ok(std::fs::read_to_string(&mine)), "keep");
    assert!(fake.read("ran").is_empty());
}

#[tokio::test]
async fn a_bad_address_starts_no_git_and_makes_no_folder() {
    let fake = Fake::new("echo ran > \"$(dirname \"$0\")/ran\"");
    let (done, _) = fake.clone("ext::sh -c touch% /tmp/x").await;
    assert_eq!(done, Err(ErrorCode::BadRequest));
    assert!(!fake.dest().exists());
    assert!(fake.read("ran").is_empty());
}

#[tokio::test]
async fn cancel_ends_git_and_what_it_started_and_removes_the_folder() {
    let fake = Fake::new(
        "echo partial > \"$dest/pack\"\nsleep 600 &\necho $! > \"$(dirname \"$0\")/child.tmp\"\n\
         mv \"$(dirname \"$0\")/child.tmp\" \"$(dirname \"$0\")/child\"\n\
         printf 'Receiving objects:   5%% (1/20)\\r' >&2\nexec sleep 600",
    );
    let cancel = CloneCancel::default();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let progress = move |stage, percent| {
        let _ = tx.send((stage, percent));
    };
    let (git, dest) = (fake.git(), fake.dest());
    let running = clone_repo(&git, "git@github.com:o/r.git", &dest, progress, &cancel);
    let cancelling = async {
        // Cancelled once git reports receiving.
        while let Some((stage, _)) = rx.recv().await {
            if stage == CloneStage::Receiving {
                cancel.cancel();
                break;
            }
        }
    };
    let (done, ()) = tokio::join!(running, cancelling);
    assert_eq!(done.err().map(|e| e.code), Some(ErrorCode::Conflict));
    assert!(!fake.dest().exists());
    let child = fake.read("child");
    let stat = format!("/proc/{}/stat", child.trim());
    let begun = std::time::Instant::now();
    loop {
        let state = std::fs::read_to_string(&stat).unwrap_or_default();
        let state = state.rsplit(") ").next().and_then(|s| s.chars().next());
        if matches!(state, None | Some('Z' | 'X')) {
            break;
        }
        assert!(begun.elapsed().as_secs() < 2, "{stat} still runs");
        std::thread::yield_now();
    }
}

/// The real git, with a global config of the test's own in which an https
/// address is rewritten to a local repository: git itself refuses it.
#[tokio::test]
async fn a_rewrite_to_a_local_repository_is_refused_by_git() {
    let dir = ok(tempfile::tempdir());
    let remote = dir.path().join("remote.git");
    let made = std::process::Command::new("git")
        .args(["init", "-q", "--bare"])
        .arg(&remote)
        .status();
    assert!(ok(made).success());
    let config = dir.path().join("gitconfig");
    let text = format!(
        "[url \"{}\"]\n\tinsteadOf = https://example.invalid/r.git\n",
        remote.display()
    );
    ok(std::fs::write(&config, text));
    let git = dir.path().join("git");
    let wrapper = format!(
        "#!/bin/sh\nGIT_CONFIG_GLOBAL='{}' GIT_CONFIG_NOSYSTEM=1 exec git \"$@\"\n",
        config.display()
    );
    ok(std::fs::write(&git, wrapper));
    ok(std::fs::set_permissions(
        &git,
        std::fs::Permissions::from_mode(0o755),
    ));
    let dest = dir.path().join("r");
    let cancel = CloneCancel::default();
    let url = "https://example.invalid/r.git";
    let done = clone_repo(&git, url, &dest, |_, _| {}, &cancel).await;
    let error = done.err();
    assert_eq!(
        error.as_ref().map(|e| e.code),
        Some(ErrorCode::BadRequest),
        "{error:?}"
    );
    assert!(!dest.exists());
}
