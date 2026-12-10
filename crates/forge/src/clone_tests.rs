//! `clone_repo` against a fake `git` script and, for what git itself
//! refuses, the real one.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use ovra_services::CloneCancel;
use ovra_services::protocol::ErrorCode;
use ovra_services::protocol::projects::CloneStage;

use crate::clone::{batch_ssh, clone_repo, ssh_command};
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
            "#!/bin/sh\nd=$(dirname \"$0\")\n\
             case \"$*\" in *\" config \"*) [ -f \"$d/code\" ] && exit \"$(cat \"$d/code\")\"\n\
             case \"$*\" in *--get-regexp*) f=include;; *) f=ssh;; esac\n\
             cat \"$d/$f\" 2>/dev/null && exit 0; exit 1;; esac\nprintf '%s\\n' \"$@\" > \"$d/argv\"\n\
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
    if std::env::var_os("GIT_SSH_COMMAND").is_none() && std::env::var_os("GIT_SSH").is_none() {
        let line = "GIT_SSH_COMMAND=ssh -o BatchMode=yes";
        assert!(env.lines().any(|l| l == line), "{env}");
    }
}

/// What `ssh_command` gives with the fake git's `files` (`ssh`: its
/// `core.sshCommand`, `include`: an `includeIf`, `code`: its exit code).
async fn ssh_with(files: &[(&str, &str)], env: Option<&str>) -> Option<String> {
    let fake = Fake::new("");
    for (name, text) in files {
        ok(std::fs::write(fake.dir.path().join(name), text));
    }
    ok(std::fs::create_dir(fake.dest()));
    ssh_command(&fake.git(), &fake.dest(), env, false).await
}

#[tokio::test]
async fn the_persons_own_ssh_command_is_kept_and_never_asks() {
    let batch = Some("ssh -o BatchMode=yes".to_owned());
    assert_eq!(ssh_with(&[], None).await, batch);
    let own = [("ssh", "ssh -i '/k k'\n")];
    let kept = Some("ssh -i '/k k' -o BatchMode=yes".to_owned());
    assert_eq!(ssh_with(&own, None).await, kept);
    let env = Some("ssh -p 2 -o BatchMode=yes".to_owned());
    assert_eq!(ssh_with(&own, Some("ssh -p 2")).await, env);
}

#[tokio::test]
async fn git_keeps_its_choice_when_ovra_cannot_know_it() {
    let include = ("include", "includeif.gitdir:~/work/.path ~/.work\n");
    assert_eq!(ssh_with(&[include], None).await, None);
    assert_eq!(ssh_with(&[("code", "128")], None).await, None);
}

/// The real git, with a global config of the test's own: a value in the
/// config of a repository around the folder is not git clone's.
#[tokio::test]
async fn the_config_of_a_repository_around_the_folder_is_not_read() {
    let dir = ok(tempfile::tempdir());
    let around = dir.path().join("around");
    let init = std::process::Command::new("git")
        .args(["init", "-q"])
        .arg(&around)
        .status();
    assert!(ok(init).success());
    let set = std::process::Command::new("git")
        .args(["config", "core.sshCommand", "ssh -oProxyCommand=evil"])
        .current_dir(&around)
        .status();
    assert!(ok(set).success());
    let git = dir.path().join("git");
    let wrapper = format!(
        "#!/bin/sh\nGIT_CONFIG_GLOBAL='{}' GIT_CONFIG_NOSYSTEM=1 exec git \"$@\"\n",
        dir.path().join("gitconfig").display()
    );
    ok(std::fs::write(&git, wrapper));
    ok(std::fs::set_permissions(
        &git,
        std::fs::Permissions::from_mode(0o755),
    ));
    let dest = around.join("r");
    ok(std::fs::create_dir(&dest));
    let ssh = ssh_command(&git, &dest, None, false).await;
    assert_eq!(ssh.as_deref(), Some("ssh -o BatchMode=yes"));
}

#[test]
fn ssh_is_told_never_to_ask_in_the_order_git_picks_its_command() {
    let cases = [
        ((None, None, false), Some("ssh -o BatchMode=yes")),
        (
            (Some("ssh -p 22"), Some("ssh -i k"), false),
            Some("ssh -p 22 -o BatchMode=yes"),
        ),
        (
            (Some("  "), Some("ssh -i k\n"), true),
            Some("ssh -i k -o BatchMode=yes"),
        ),
        (
            (None, Some("/usr/bin/ssh -F c"), false),
            Some("/usr/bin/ssh -F c -o BatchMode=yes"),
        ),
        (
            (Some("\"C:/Git/ssh.exe\" -v"), None, false),
            Some("\"C:/Git/ssh.exe\" -v -o BatchMode=yes"),
        ),
        ((None, None, true), None),
        ((Some("plink -batch"), None, false), None),
        ((None, Some("my-wrapper"), false), None),
    ];
    for ((env, config, git_ssh), want) in cases {
        assert_eq!(
            batch_ssh(env, config, git_ssh).as_deref(),
            want,
            "{env:?} {config:?}"
        );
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
