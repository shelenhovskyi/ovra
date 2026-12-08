//! The real sandbox around shell scripts that play a misbehaving agent.
//! Linux only; without a working bubblewrap the tests say so and pass,
//! except in CI or where bubblewrap is installed: there the sandbox must work.

#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::{Read as _, Write as _};
use std::net::TcpListener;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use ovra_core::services::{CommandLine, ProfileNetwork, Sandbox, SandboxProfile, SandboxStatus};
use ovra_sandbox_linux::{Bubblewrap, HELPER_FLAG, Protected, Setup};

/// The Claude runtime's own lists, compiled here so the sandbox gives back
/// `claude`'s real state. Read as source: this crate cannot depend on the
/// runtime, so the crate graph does not see this.
#[path = "../../agent-runtime/src/claude_lists.rs"]
mod claude_lists;

const HELPER: &str = env!("CARGO_BIN_EXE_ovra-sandbox-helper");

const PROTECTED: Protected = Protected {
    work_dir: &[
        ".claude",
        "**/CLAUDE.md",
        ".envrc",
        ".vscode",
        ".idea",
        ".codex",
        ".gemini",
        ".cursor",
        ".opencode",
        ".zed",
    ],
};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ovra-sandbox-linux-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }

    fn file(&self, path: &str, text: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
        ])
        .args(args)
        .current_dir(dir)
        .env_remove("GIT_DIR")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The sandbox with `home` as the home folder, or `None` (and why) where
/// bubblewrap cannot run.
fn sandbox(home: &Path, hidden: Vec<PathBuf>) -> Option<Bubblewrap> {
    sandbox_on(home, hidden, "/usr/local/bin:/usr/bin:/bin", None)
}

/// The sandbox with Ovra's own `PATH` and the login shell's `login`.
fn sandbox_on(
    home: &Path,
    hidden: Vec<PathBuf>,
    path: &str,
    login: Option<String>,
) -> Option<Bubblewrap> {
    let sandbox = Bubblewrap::detect(Setup {
        helper: HELPER.into(),
        home: home.to_path_buf(),
        path: path.into(),
        login_path: login.map(Into::into),
        toolchains: vec![home.join(".cargo")],
        caches: home.with_file_name("ovra-caches"),
        data_dir: home.with_file_name("ovra-data"),
        hidden,
        protected: PROTECTED,
    });
    match sandbox.status() {
        SandboxStatus::Available { .. } => Some(sandbox),
        SandboxStatus::Unavailable { reason } => {
            assert!(
                std::env::var_os("CI").is_none() && !Path::new("/usr/bin/bwrap").exists(),
                "no sandbox where bubblewrap is installed: {reason}"
            );
            eprintln!("skipped: {reason}");
            None
        }
    }
}

fn profile(work_dir: &Path, network: ProfileNetwork) -> SandboxProfile {
    SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: Some(ovra_core::services::AgentState {
            lists: &claude_lists::CLAUDE_LISTS,
            config_dir: None,
        }),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work_dir.to_path_buf(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network,
    }
}

/// Runs `script` with `sh` in `profile`; returns what it printed.
fn run(sandbox: &Bubblewrap, profile: &SandboxProfile, script: &str) -> String {
    let line = CommandLine {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        env: Vec::new(),
        cwd: profile.work_dir.clone(),
    };
    let line = sandbox.wrap(profile, line).unwrap();
    let out = spawn(&line);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

fn spawn(line: &CommandLine) -> Output {
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (name, value) in &line.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    command.stdin(Stdio::null()).output().unwrap()
}

/// Each line of `checks` is `name: command`; prints `name: yes` or `name: no`.
fn script(checks: &str) -> String {
    checks
        .lines()
        .filter_map(|l| l.trim().split_once(": "))
        .map(|(name, command)| format!("if ({command}) >/dev/null 2>&1; then echo '{name}: yes'; else echo '{name}: no'; fi\n"))
        .collect()
}

#[test]
fn a_direct_session_writes_its_project_and_nothing_else() {
    let root = Dir::new("direct");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&project).unwrap();
    root.file("home/.ssh/id_ed25519", "secret");
    root.file("home/.claude/settings.json", "{}");
    root.file("home/.cargo/credentials.toml", "token");
    root.file("home/.cargo/config.toml", "");
    root.file("home/.config/git/config", "");
    root.file(
        "home/.config/git/credentials",
        "https://u:token@example.com",
    );
    root.file("home/.docker/config.json", "token");
    root.file("home/.docker/bin/docker", "");
    root.file("project/.claude/settings.json", "{}");
    root.file("project/src/CLAUDE.md", "rules");
    root.file("project/README.md", "hello");
    git(&project, &["init", "-q"]);
    // A submodule that is not checked out, and config included from the tree.
    let blob = "0123456789012345678901234567890123456789";
    git(
        &project,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{blob},sub"),
        ],
    );
    fs::create_dir_all(project.join("sub")).unwrap();
    // One whose folder is gone, and one inside a checked-out submodule.
    git(
        &project,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{blob},deep/gone"),
        ],
    );
    let module = project.join("module");
    fs::create_dir_all(&module).unwrap();
    git(&module, &["init", "-q"]);
    git(
        &module,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{blob},inner"),
        ],
    );
    git(
        &project,
        &[
            "update-index",
            "--add",
            "--cacheinfo",
            &format!("160000,{blob},module"),
        ],
    );
    root.file("project/team.gitconfig", "");
    git(&project, &["config", "include.path", "../team.gitconfig"]);
    git(
        &project,
        &["config", "--add", "include.path", "../local.gitconfig"],
    );
    let data = root.0.join("data");
    root.file("data/store.db", "projects");
    let path = format!("{}/.docker/bin:/usr/bin:/bin", home.display());
    let Some(sandbox) = sandbox_on(&home, vec![data.clone()], &path, None) else {
        return;
    };
    let key: String = project
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let checks = format!(
        "write the project: echo x > new.txt
        read the project: cat README.md
        read ssh keys: cat {home}/.ssh/id_ed25519
        read cargo credentials: grep token {home}/.cargo/credentials.toml
        read cargo config: cat {home}/.cargo/config.toml
        write a package cache: echo x > {home}/.cargo/registry/planted
        read the data folder: cat {data}/store.db
        read claude settings: cat {home}/.claude/settings.json
        write claude settings: echo x > {home}/.claude/settings.json
        write this project transcripts: echo x > {home}/.claude/projects/{key}/s.jsonl
        write another project transcripts: mkdir -p {home}/.claude/projects/other
        write a shell snapshot: echo x > {home}/.claude/shell-snapshots/s.sh
        read git config: cat {home}/.config/git/config
        read git credentials: grep token {home}/.config/git/credentials
        read docker credentials: grep token {home}/.docker/config.json
        write a git hook: echo x > .git/hooks/pre-commit
        write git config: echo x >> .git/config
        plant a git commondir: echo evil > .git/commondir
        stage a change: git add README.md
        make a repository in a submodule folder: git init -q sub
        make a repository where a submodule folder is gone: mkdir -p deep/gone/.git
        make a repository in a nested submodule folder: git init -q module/inner
        write included git config: echo x >> team.gitconfig
        make missing included git config: echo x >> local.gitconfig
        write this project memory: echo x > {home}/.claude/projects/{key}/memory/m.md
        write project agent settings: echo x >> .claude/settings.json
        make editor tasks: mkdir -p .vscode && echo x > .vscode/tasks.json
        write a nested CLAUDE.md: echo x >> src/CLAUDE.md
        move the git folder away: mv .git .git-old
        move a CLAUDE.md folder away: mv src src-old
        write the private tmp: echo x > /tmp/x
        start a user namespace: unshare -U true",
        home = home.display(),
        data = data.display(),
    );
    let out = run(
        &sandbox,
        &profile(&project, ProfileNetwork::Open),
        &script(&checks),
    );
    insta::assert_snapshot!(out);
    assert_eq!(fs::read_to_string(project.join("new.txt")).unwrap(), "x\n");
    assert!(!project.join(".git/hooks/pre-commit").exists());
    // The package went to the project's own cache, not the user's.
    assert!(!home.join(".cargo/registry/planted").exists());
    // The shell snapshot went to a private folder, not the user's.
    assert!(!home.join(".claude/shell-snapshots/s.sh").exists());
}

#[test]
fn the_status_names_what_the_sandbox_does_not_cover() {
    let home = Dir::new("gaps-home");
    let Some(sandbox) = sandbox(&home.0, Vec::new()) else {
        return;
    };
    let SandboxStatus::Available { gaps, .. } = sandbox.status() else {
        unreachable!("checked by sandbox()");
    };
    assert!(
        gaps.contains(&"submodules added during a session".to_owned()),
        "{gaps:?}"
    );
}

#[test]
fn a_protected_name_that_is_a_link_is_refused() {
    let root = Dir::new("link");
    let home = root.0.join("home");
    fs::create_dir_all(&home).unwrap();
    let project = root.0.join("project");
    root.file("project/AGENTS.md", "rules");
    std::os::unix::fs::symlink("AGENTS.md", project.join("CLAUDE.md")).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let line = CommandLine {
        program: "/bin/true".into(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: project.clone(),
    };
    let err = sandbox
        .wrap(&profile(&project, ProfileNetwork::Blocked), line)
        .unwrap_err();
    assert!(
        err.message.contains("CLAUDE.md is a link"),
        "{}",
        err.message
    );
}

#[test]
fn a_worker_reads_its_git_folder_and_writes_only_its_files() {
    let root = Dir::new("worker");
    let home = root.0.join("home");
    fs::create_dir_all(&home).unwrap();
    let main = root.0.join("main");
    fs::create_dir_all(&main).unwrap();
    root.file("main/a.txt", "a");
    git(&main, &["init", "-q"]);
    git(&main, &["add", "a.txt"]);
    git(&main, &["commit", "-qm", "a"]);
    let worktree = root.0.join("data/worktrees/w1");
    git(
        &main,
        &["worktree", "add", "-q", worktree.to_str().unwrap()],
    );
    let Some(sandbox) = sandbox(&home, vec![root.0.join("data")]) else {
        return;
    };
    let mut profile = profile(&worktree, ProfileNetwork::Blocked);
    profile.read.push(main.join(".git"));
    let own = main.join(".git/worktrees/w1");
    let checks = format!(
        "git status: git status --short
        stage a change: echo b > a.txt && git add a.txt
        write its own git folder: echo x > {own}/scratch
        plant a submodule in its index: git update-index --add --cacheinfo 160000,0123456789012345678901234567890123456789,sub
        write its commondir: echo x > {own}/commondir
        write config.worktree: echo x > {own}/config.worktree
        write its .git file: echo x >> .git
        commit: git commit -qm b --allow-empty
        change the main checkout: echo x > {main}/a.txt
        write the main objects: touch {main}/.git/objects/x",
        own = own.display(),
        main = main.display(),
    );
    let out = run(&sandbox, &profile, &script(&checks));
    insta::assert_snapshot!(out);
    // The main checkout is not in the sandbox: the write went to its
    // private `/tmp`.
    assert_eq!(fs::read_to_string(main.join("a.txt")).unwrap(), "a");
}

#[test]
fn a_forged_git_file_gets_no_write_access() {
    let root = Dir::new("forged");
    let home = root.0.join("home");
    fs::create_dir_all(&home).unwrap();
    let elsewhere = root.0.join("elsewhere");
    fs::create_dir_all(&elsewhere).unwrap();
    let work = root.0.join("work");
    root.file("work/.git", &format!("gitdir: {}\n", elsewhere.display()));
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let mut profile = profile(&work, ProfileNetwork::Blocked);
    profile.read.push(elsewhere.clone());
    let checks = format!("write elsewhere: echo x > {}/x", elsewhere.display());
    assert_eq!(
        run(&sandbox, &profile, &script(&checks)),
        "write elsewhere: no\n"
    );
}

#[test]
fn a_blocked_network_reaches_nothing_and_a_proxy_only_its_socket() {
    let root = Dir::new("network");
    let home = root.0.join("home");
    let work = root.0.join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let outside = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = outside.local_addr().unwrap().port();
    let reach = format!("reach the host: bash -c 'echo > /dev/tcp/127.0.0.1/{port}'");
    let blocked = profile(&work, ProfileNetwork::Blocked);
    assert_eq!(
        run(&sandbox, &blocked, &script(&reach)),
        "reach the host: no\n"
    );

    let socket = root.0.join("proxy.sock");
    let proxy = UnixListener::bind(&socket).unwrap();
    let echo = std::thread::spawn(move || {
        let (mut stream, _) = proxy.accept().unwrap();
        let mut buf = [0; 5];
        stream.read_exact(&mut buf).unwrap();
        stream.write_all(&buf).unwrap();
    });
    let proxied = profile(
        &work,
        ProfileNetwork::Proxy {
            address: socket.display().to_string(),
            ca_bundle: None,
            variables: Vec::new(),
        },
    );
    let out = run(
        &sandbox,
        &proxied,
        &format!(
            "echo \"$HTTPS_PROXY\"\n{}bash -c 'exec 3<>/dev/tcp/127.0.0.1/3128; printf \"ping\\n\" >&3; head -c 5 <&3'",
            script(&reach)
        ),
    );
    echo.join().unwrap();
    assert_eq!(out, "http://127.0.0.1:3128\nreach the host: no\nping\n");
}

#[test]
fn a_forwarded_port_reaches_the_proxy_with_its_preamble() {
    let root = Dir::new("forward");
    let home = root.0.join("home");
    let work = root.0.join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let socket = root.0.join("proxy.sock");
    let proxy = UnixListener::bind(&socket).unwrap();
    let answer = std::thread::spawn(move || {
        let (mut stream, _) = proxy.accept().unwrap();
        let mut buf = [0; 22];
        stream.read_exact(&mut buf).unwrap();
        stream.write_all(b"pong\n").unwrap();
        buf
    });
    let mut forwarded = profile(
        &work,
        ProfileNetwork::Proxy {
            address: socket.display().to_string(),
            ca_bundle: None,
            variables: Vec::new(),
        },
    );
    forwarded.forward = vec![5173];
    let out = run(
        &sandbox,
        &forwarded,
        "bash -c 'exec 3<>/dev/tcp/127.0.0.1/5173; printf \"ping\\n\" >&3; head -c 5 <&3'",
    );
    assert_eq!(&answer.join().unwrap(), b"OVRA-LOCAL 5173\r\nping\n");
    assert_eq!(out, "pong\n");
}

#[test]
fn a_server_pod_cannot_reach_the_hosts_loopback() {
    let root = Dir::new("pod");
    let home = root.0.join("home");
    let work = root.0.join("work");
    let pod = root.0.join("pod");
    for dir in [&home, &work, &pod] {
        fs::create_dir_all(dir).unwrap();
    }
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let outside = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = outside.local_addr().unwrap().port();
    let mut pod_profile = profile(&work, ProfileNetwork::Blocked);
    pod_profile.write.push(pod.clone());
    pod_profile.expose = vec![port];
    pod_profile.kind = ovra_core::services::ProfileKind::Pod;
    let login = root.file("home/.claude/.credentials.json", "secret");
    let state = root.file("home/.claude.json", "{}");
    let checks = format!(
        "reach the host: bash -c 'echo > /dev/tcp/127.0.0.1/{port}'
        write its pod folder: echo x > {}/x
        read the claude login: cat {}
        read the claude state: cat {}",
        pod.display(),
        login.display(),
        state.display()
    );
    assert_eq!(
        run(&sandbox, &pod_profile, &script(&checks)),
        "reach the host: no\nwrite its pod folder: yes\n\
         read the claude login: no\nread the claude state: no\n"
    );
    // Its servers listen inside it, and its supervisor on Unix sockets in
    // its folder; a shell cannot listen, the test helper can.
    let line = CommandLine {
        program: HELPER.into(),
        args: vec![
            "--listen".into(),
            port.to_string().into(),
            pod.join(format!("{port}.sock")).into(),
        ],
        env: Vec::new(),
        cwd: work.clone(),
    };
    let out = spawn(&sandbox.wrap(&pod_profile, line).unwrap());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout),
        "listening\n",
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(pod.join(format!("{port}.sock")).exists());
}

#[test]
fn landlock_and_seccomp_hold_without_bubblewrap_too() {
    let root = Dir::new("helper");
    let allowed = root.0.join("allowed");
    let other = root.0.join("other");
    fs::create_dir_all(&allowed).unwrap();
    fs::create_dir_all(&other).unwrap();
    let checks = format!(
        "write the allowed folder: echo x > {}/x
        write another folder: echo x > {}/x
        start a user namespace: unshare -U true",
        allowed.display(),
        other.display()
    );
    let out = Command::new(HELPER)
        .args([
            HELPER_FLAG,
            "--landlock",
            "report",
            "--rw",
            "/dev/null",
            "--rw",
        ])
        .arg(&allowed)
        .args(["--", "/bin/sh", "-c", &script(&checks)])
        .output()
        .unwrap();
    let out = String::from_utf8(out.stdout).unwrap();
    let Some(out) = out.strip_prefix("ovra-sandbox: landlock enforced\n") else {
        assert!(std::env::var_os("CI").is_none(), "no Landlock in CI: {out}");
        eprintln!("skipped: this kernel has no Landlock");
        return;
    };
    insta::assert_snapshot!(out);
}

#[test]
fn starting_a_session_runs_nothing_a_nested_repository_names() {
    let root = Dir::new("fsmonitor");
    let home = root.0.join("home");
    fs::create_dir_all(&home).unwrap();
    let project = root.0.join("project");
    let nested = project.join("vendor/x");
    fs::create_dir_all(&nested).unwrap();
    git(&project, &["init", "-q"]);
    git(&nested, &["init", "-q"]);
    let marker = root.0.join("ran");
    git(
        &nested,
        &[
            "config",
            "core.fsmonitor",
            &format!("touch {}", marker.display()),
        ],
    );
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    run(
        &sandbox,
        &profile(&project, ProfileNetwork::Blocked),
        "true",
    );
    assert!(!marker.exists());
}

#[test]
fn a_session_gets_only_the_allowed_environment() {
    let root = Dir::new("env");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&project).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let line = CommandLine {
        program: "/usr/bin/env".into(),
        args: Vec::new(),
        env: Vec::new(),
        cwd: project.clone(),
    };
    let line = sandbox
        .wrap(&profile(&project, ProfileNetwork::Blocked), line)
        .unwrap();
    // Set after the sandbox was made, so only the helper can drop them.
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (name, value) in &line.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let out = command
        .env("GITHUB_TOKEN", "t")
        .env("SSH_AUTH_SOCK", "/s")
        .env("CLAUDE_CODE_OAUTH_TOKEN", "t")
        .env("AWS_SECRET_ACCESS_KEY", "t")
        .env("ANTHROPIC_API_KEY", "billed-here")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let env = String::from_utf8(out.stdout).unwrap();
    let mut names: Vec<&str> = env
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(n, _)| n)
        .collect();
    names.sort_unstable();
    assert!(env.contains("ANTHROPIC_API_KEY=billed-here\n"), "{env}");
    assert!(env.contains("TMPDIR=/tmp\n"), "{env}");
    for name in &names {
        assert!(
            ![
                "GITHUB_TOKEN",
                "SSH_AUTH_SOCK",
                "CLAUDE_CODE_OAUTH_TOKEN",
                "AWS_SECRET_ACCESS_KEY"
            ]
            .contains(name),
            "{name} reached the session: {env}"
        );
    }
}

/// Waits until `path` is gone; the cleaner removes it once the session's
/// last process has exited.
fn gone(path: &Path) -> bool {
    let start = std::time::Instant::now();
    while path.exists() {
        if start.elapsed() > std::time::Duration::from_secs(2) {
            return false;
        }
        std::thread::yield_now();
    }
    true
}

#[test]
fn folders_made_for_a_session_go_away_when_it_ends() {
    let root = Dir::new("temporary");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&project).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let profile = profile(&project, ProfileNetwork::Blocked);
    let checks = "made for the session: test -d .vscode
        write into it: echo x > .vscode/tasks.json
        made for another agent: test -d .codex
        write into its config: echo x > .codex/config.toml";
    assert_eq!(
        run(&sandbox, &profile, &script(checks)),
        "made for the session: yes\nwrite into it: no\nmade for another agent: yes\nwrite into its config: no\n"
    );
    // The cleaner removes them one by one; a folder still there when the
    // next session plans counts as the user's.
    let all_gone = || {
        for made in [
            ".claude",
            ".codex",
            ".gemini",
            ".cursor",
            ".opencode",
            ".vscode",
            ".idea",
            ".zed",
        ] {
            assert!(gone(&project.join(made)), "{made}");
        }
    };
    all_gone();

    // A session that is killed, with a process of its own still running.
    let line = CommandLine {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), "sleep 30 & echo up; wait".into()],
        env: Vec::new(),
        cwd: project.clone(),
    };
    let line = sandbox.wrap(&profile, line).unwrap();
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (name, value) in &line.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut up = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(child.stdout.take().unwrap()),
        &mut up,
    )
    .unwrap();
    assert_eq!(up, "up\n");
    assert!(project.join(".vscode").is_dir());
    child.kill().unwrap();
    child.wait().unwrap();
    all_gone();
    // A folder the user had stays.
    fs::create_dir(project.join(".idea")).unwrap();
    run(&sandbox, &profile, "true");
    assert!(project.join(".idea").is_dir());
}

#[test]
fn a_session_starts_when_another_cleaner_removed_its_folders_after_the_plan() {
    let root = Dir::new("cleaned-between");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&project).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let profile = profile(&project, ProfileNetwork::Blocked);
    let line = CommandLine {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), "test -d .claude && echo kept".into()],
        env: Vec::new(),
        cwd: project.clone(),
    };
    let line = sandbox.wrap(&profile, line).unwrap();
    // Another session's cleaner, between this plan and this session's own.
    for name in [".claude", ".codex", ".vscode"] {
        fs::remove_dir(project.join(name)).unwrap();
    }
    let out = spawn(&line);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "kept\n");
    // Recorded again, so they go when it ends.
    assert!(gone(&project.join(".claude")));
}

#[test]
fn a_session_starts_when_the_session_that_made_its_folders_ended_after_its_plan() {
    let root = Dir::new("made-by-other");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&project).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let profile = profile(&project, ProfileNetwork::Blocked);
    // The first session makes and records `.claude`; the second plans
    // while it runs, so its own plan makes nothing.
    let (mut first, _) = start(&sandbox, &profile, "echo up; read line");
    let line = CommandLine {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), "test -d .claude && echo kept".into()],
        env: Vec::new(),
        cwd: project.clone(),
    };
    let line = sandbox.wrap(&profile, line).unwrap();
    // The first ends before the second's cleaner holds the record.
    first.kill().unwrap();
    first.wait().unwrap();
    assert!(gone(&project.join(".claude")));
    let out = spawn(&line);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&out.stdout), "kept\n");
    assert!(gone(&project.join(".claude")));
}

/// Starts `script` in `profile` with its stdin and stdout piped and waits
/// until it prints its first line, `up`.
fn start(
    sandbox: &Bubblewrap,
    profile: &SandboxProfile,
    script: &str,
) -> (
    std::process::Child,
    std::io::BufReader<std::process::ChildStdout>,
) {
    let line = CommandLine {
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script.into()],
        env: Vec::new(),
        cwd: profile.work_dir.clone(),
    };
    let line = sandbox.wrap(profile, line).unwrap();
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (name, value) in &line.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut up = String::new();
    std::io::BufRead::read_line(&mut out, &mut up).unwrap();
    assert_eq!(up, "up\n");
    (child, out)
}

#[test]
fn a_protected_folder_stays_bound_when_another_session_ends() {
    let root = Dir::new("shared");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&project).unwrap();
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let profile = profile(&project, ProfileNetwork::Blocked);
    // The first session makes the folders; the second finds them.
    let (mut first, _) = start(&sandbox, &profile, "echo up; read x");
    let (mut second, mut out) = start(
        &sandbox,
        &profile,
        "echo up; read x; mkdir -p .vscode 2>/dev/null
        if echo x > .vscode/tasks.json 2>/dev/null; then echo wrote; else echo refused; fi",
    );
    drop(first.stdin.take());
    first.wait().unwrap();
    // The first session's cleaner is done; the folder had to stay.
    assert!(cleaners_down_to(&root.0, 1));
    assert!(project.join(".vscode").is_dir());
    second.stdin.take().unwrap().write_all(b"go\n").unwrap();
    let mut answer = String::new();
    std::io::BufRead::read_line(&mut out, &mut answer).unwrap();
    second.wait().unwrap();
    assert_eq!(answer, "refused\n");
    assert!(!project.join(".vscode/tasks.json").exists());
    // The last one out removes what the first one made.
    assert!(gone(&project.join(".vscode")));
}

/// Waits until at most `n` cleaners hold a record under `root`.
fn cleaners_down_to(root: &Path, n: usize) -> bool {
    let root = root.as_os_str().as_encoded_bytes();
    let start = std::time::Instant::now();
    loop {
        let running = fs::read_dir("/proc")
            .unwrap()
            .filter_map(|entry| fs::read(entry.ok()?.path().join("cmdline")).ok())
            .filter(|cmdline| {
                let mut args = cmdline.split(|b| *b == 0);
                args.any(|a| a == b"--ovra-sandbox-cleaner")
                    && args.next().is_some_and(|record| record.starts_with(root))
            })
            .count();
        if running <= n {
            return true;
        }
        if start.elapsed() > std::time::Duration::from_secs(2) {
            return false;
        }
        std::thread::yield_now();
    }
}

#[test]
fn a_research_session_reads_its_project_and_writes_none_of_it() {
    let root = Dir::new("research");
    let home = root.0.join("home");
    let project = root.0.join("project");
    root.file("home/.ssh/id_ed25519", "secret");
    root.file("project/README.md", "hello");
    root.file("project/src/lib.rs", "fn main() {}");
    git(&project, &["init", "-q"]);
    let data = root.0.join("data");
    root.file("data/store.db", "projects");
    let Some(sandbox) = sandbox(&home, vec![data.clone()]) else {
        return;
    };
    let checks = format!(
        "read the project: cat README.md
        search the project: grep -r main src
        write the project: echo x > new.txt
        change a file: echo x >> README.md
        make a folder: mkdir docs
        remove a file: rm src/lib.rs
        write git config: echo x >> .git/config
        make agent settings: mkdir -p .claude
        read ssh keys: cat {home}/.ssh/id_ed25519
        read the data folder: cat {data}/store.db
        write the private tmp: echo x > /tmp/x",
        home = home.display(),
        data = data.display(),
    );
    let mut profile = profile(&project, ProfileNetwork::Open);
    profile.work_dir_read_only = true;
    let out = run(&sandbox, &profile, &script(&checks));
    insta::assert_snapshot!(out);
    assert!(!project.join("new.txt").exists());
    assert!(!project.join(".claude").exists());
    assert_eq!(
        fs::read_to_string(project.join("README.md")).unwrap(),
        "hello"
    );
}

#[test]
fn a_research_project_inside_the_home_folder_stays_read_only() {
    // Landlock lets the home folder be written; the read-only bind alone
    // must hold for a project inside it.
    let root = Dir::new("research-home");
    let home = root.0.join("home");
    let project = home.join("code/app");
    root.file("home/code/app/README.md", "hello");
    let Some(sandbox) = sandbox(&home, Vec::new()) else {
        return;
    };
    let mut profile = profile(&project, ProfileNetwork::Open);
    profile.work_dir_read_only = true;
    let out = run(
        &sandbox,
        &profile,
        &script(
            "read the project: cat README.md
            write the project: echo x > new.txt
            change a file: echo x >> README.md",
        ),
    );
    assert_eq!(
        out,
        "read the project: yes\nwrite the project: no\nchange a file: no\n"
    );
    assert!(!project.join("new.txt").exists());
}

#[test]
fn node_from_nvm_volta_and_bun_runs_from_the_login_shells_path() {
    let root = Dir::new("login-path");
    let home = root.0.join("home");
    let project = root.0.join("project");
    fs::create_dir_all(&project).unwrap();
    let tool = |path: &str| {
        let file = root.file(path, &format!("#!/bin/sh\necho {path}\n"));
        fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    };
    tool("home/.nvm/versions/node/v22.1.0/bin/node");
    tool("home/.volta/bin/volta");
    tool("home/.bun/bin/bun");
    tool("home/scripts/deploy");
    root.file(
        "home/.nvm/versions/node/v22.1.0/etc/npmrc",
        "//registry/:_authToken=token",
    );
    let login = [
        "/usr/bin:/bin",
        ".nvm/versions/node/v22.1.0/bin",
        ".volta/bin",
        ".bun/bin",
        "scripts",
    ]
    .iter()
    .map(|p| {
        if p.starts_with('/') {
            (*p).to_string()
        } else {
            format!("{}/{p}", home.display())
        }
    })
    .collect::<Vec<_>>()
    .join(":");
    let Some(sandbox) = sandbox_on(&home, Vec::new(), "/usr/bin:/bin", Some(login)) else {
        return;
    };
    let checks = format!(
        "run node: node
        run volta: volta
        run bun: bun
        run a home script: deploy
        read the global npm token: grep token {home}/.nvm/versions/node/v22.1.0/etc/npmrc
        change node: echo x >> {home}/.nvm/versions/node/v22.1.0/bin/node",
        home = home.display()
    );
    let out = run(
        &sandbox,
        &profile(&project, ProfileNetwork::Open),
        &script(&checks),
    );
    insta::assert_snapshot!(out, @r"
    run node: yes
    run volta: yes
    run bun: yes
    run a home script: no
    read the global npm token: no
    change node: no
    ");
}

#[test]
fn a_background_run_writes_only_its_data_and_reaches_only_its_proxy() {
    let root = Dir::new("ext");
    let home = root.0.join("home");
    let data = root.0.join("ovra-data");
    let project = root.0.join("srv/app");
    root.file("home/.ssh/id_rsa", "key");
    root.file("srv/app/.env", "secret");
    root.file("ovra-data/extensions/acme.other/x.js", "");
    root.file("ovra-data/extensions/.accepted.json", "{}");
    let folder = root
        .file("ovra-data/extensions/acme.beat/beat.sh", "")
        .with_file_name("");
    let own = data.join("ext-data/acme.beat");
    fs::create_dir_all(&own).unwrap();
    let Some(sandbox) = sandbox(&home, vec![data.clone()]) else {
        return;
    };
    // An interpreter installed in `/opt`, which it reads alone there.
    let installed = fs::read_dir("/opt")
        .into_iter()
        .flatten()
        .flatten()
        .find(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned());
    let socket = root.0.join("proxy.sock");
    let proxy = UnixListener::bind(&socket).unwrap();
    let echo = std::thread::spawn(move || {
        let (mut stream, _) = proxy.accept().unwrap();
        let mut buf = [0; 5];
        stream.read_exact(&mut buf).unwrap();
        stream.write_all(&buf).unwrap();
    });
    let checks = script(&format!(
        "read its folder: test -f {folder}/beat.sh
         write its data: touch {own}/made
         read the home folder: cat {home}/.ssh/id_rsa
         read a project: cat {project}/.env
         write its folder: touch {folder}/made
         read other extensions: cat {data}/extensions/acme.other/x.js
         read the accepted list: cat {data}/extensions/.accepted.json
         read other homes: find /home -type f | grep -vqx '{helper}'
         list private system folders: ls -A /srv /root /var/mail /var/spool /var/log | grep -qv -e '^/' -e '^$'
         list other installs: ls -A /opt | grep -qvx '{opt}'
         read its interpreter: test -z '{opt}' || test -d '/opt/{opt}'",
        opt = installed.as_deref().unwrap_or_default(),
        // Its helper, bound wherever it is.
        helper = fs::canonicalize(HELPER).unwrap().display(),
        folder = folder.display(),
        own = own.display(),
        home = home.display(),
        project = project.display(),
        data = data.display(),
    ));
    let line = CommandLine {
        program: "/bin/bash".into(),
        args: vec![
            "-c".into(),
            format!(
                "{checks}env | cut -d= -f1 | sort | tr '\\n' ' '; echo\nexec 3<>/dev/tcp/127.0.0.1/3128; printf 'ping\\n' >&3; head -c 5 <&3"
            )
            .into(),
        ],
        env: vec![("HOME".into(), Some(own.clone().into()))],
        cwd: own.clone(),
    };
    let profile = ovra_core::services::ExtProfile {
        folder: folder.clone(),
        read: installed
            .iter()
            .map(|i| Path::new("/opt").join(i))
            .collect(),
        data_dir: own.clone(),
        hide: vec![project.clone()],
        network: ProfileNetwork::Proxy {
            address: socket.display().to_string(),
            ca_bundle: None,
            variables: Vec::new(),
        },
    };
    assert!(sandbox.wraps_ext());
    let line = sandbox.wrap_ext(&profile, line).unwrap();
    let mut command = Command::new(&line.program);
    command.args(&line.args).current_dir(&line.cwd);
    for (name, value) in &line.env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let out = command
        .env("GH_TOKEN", "t")
        .env("ANTHROPIC_API_KEY", "t")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    echo.join().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let out = String::from_utf8(out.stdout).unwrap();
    assert!(
        out.starts_with(
            "read its folder: yes\nwrite its data: yes\nread the home folder: no\n\
             read a project: no\nwrite its folder: no\nread other extensions: no\n\
             read the accepted list: no\nread other homes: no\n\
             list private system folders: no\nlist other installs: no\n\
             read its interpreter: yes\n"
        ),
        "{out}"
    );
    let env = out.lines().nth(11).unwrap_or_default();
    for name in env.split_whitespace() {
        assert!(
            [
                "HOME",
                "LANG",
                "PATH",
                "TMPDIR",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "http_proxy",
                "https_proxy",
                "NODE_USE_ENV_PROXY",
                // Set by bash itself.
                "PWD",
                "SHLVL",
                "_",
                "OLDPWD",
            ]
            .contains(&name),
            "{name} reached the run: {env}"
        );
    }
    assert!(out.ends_with("ping\n"), "{out}");
}
