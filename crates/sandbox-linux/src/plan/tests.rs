#![allow(clippy::unwrap_used)]

use std::ffi::OsStr;

use super::*;

/// The Claude runtime's own lists, compiled here so the plans below are
/// those of `claude`'s real state. Read as source: this crate cannot depend
/// on the runtime, so the crate graph does not see this.
#[path = "../../../agent-runtime/src/claude_lists.rs"]
mod claude_lists;

/// `claude`'s state, in the account's folder `config_dir` if given.
fn claude(config_dir: Option<PathBuf>) -> Option<AgentState> {
    Some(AgentState {
        lists: &claude_lists::CLAUDE_LISTS,
        config_dir,
    })
}

const PROTECTED: Protected = Protected {
    work_dir: &[".claude", "**/CLAUDE.md"],
};

struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ovra-plan-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(fs::canonicalize(dir).unwrap())
    }

    fn dir(&self, path: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn file(&self, path: &str) -> PathBuf {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "").unwrap();
        path
    }

    fn setup(&self, path: &str) -> Setup {
        Setup {
            helper: self.file("bin/ovra"),
            home: self.dir("home"),
            path: path
                .replace("HOME", &self.0.join("home").display().to_string())
                .into(),
            login_path: None,
            toolchains: vec![self.0.join("home/.cargo")],
            hidden: vec![self.0.join("data")],
            data_dir: self.0.join("data"),
            caches: self.0.join("data/sandbox-caches"),
            protected: PROTECTED,
        }
    }

    /// Ovra's environment in these tests: two kept names, the rest removed.
    fn outer_env() -> Vec<OsString> {
        [
            "HOME",
            "LANG",
            "GITHUB_TOKEN",
            "SSH_AUTH_SOCK",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "CLAUDECODE",
        ]
        .map(Into::into)
        .to_vec()
    }

    /// The arguments of `line`, one per line, with this root as `ROOT`.
    fn show(&self, line: &CommandLine) -> String {
        let root = self.0.display().to_string();
        let key = project_key(&self.0);
        let mut out = String::new();
        let mut args = line.args.iter().map(|a| {
            a.to_string_lossy()
                .replace(&root, "ROOT")
                .replace(&key, "-ROOT")
        });
        while let Some(arg) = args.next() {
            out.push_str(&arg);
            if arg.starts_with("--") && !arg.starts_with("--unshare") && arg != "--" {
                match arg.as_str() {
                    "--ro-bind" | "--bind" => {
                        let (from, to) = (
                            args.next().unwrap_or_default(),
                            args.next().unwrap_or_default(),
                        );
                        if from == to {
                            out.push_str(&format!(" {from}"));
                        } else {
                            out.push_str(&format!(" {from} {to}"));
                        }
                    }
                    "--cap-drop" | "--tmpfs" | "--chdir" | "--rw" | "--landlock" | "--dev"
                    | "--proc" => {
                        out.push_str(&format!(" {}", args.next().unwrap_or_default()));
                    }
                    _ => {}
                }
            }
            out.push('\n');
        }
        for (name, value) in &line.env {
            let value = value
                .as_deref()
                .map(|v| v.to_string_lossy().replace(&root, "ROOT"));
            out.push_str(&format!("env {} = {value:?}\n", name.to_string_lossy()));
        }
        // The resolver's file kept under `/run` depends on the machine
        // (systemd-resolved's stub, or none).
        out.lines()
            .filter(|l| !l.starts_with("--ro-bind /run/"))
            .map(|l| format!("{l}\n"))
            .collect()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn profile(work_dir: &Path) -> SandboxProfile {
    SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude(None),
        project: Some(ProjectId("p1".into())),
        work_env: None,
        grants: Vec::new(),
        work_dir: work_dir.to_path_buf(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Open,
    }
}

fn line(program: &Path, cwd: &Path) -> CommandLine {
    CommandLine {
        program: program.to_path_buf(),
        args: vec!["-p".into()],
        env: vec![("CLAUDECODE".into(), None)],
        cwd: cwd.to_path_buf(),
    }
}

#[test]
fn a_direct_session_in_a_repository() {
    let root = Root::new("direct");
    let project = root.dir("projects/app");
    root.file("projects/app/.claude/settings.json");
    root.file("projects/app/docs/guide/CLAUDE.md");
    root.file("projects/app/.git/config");
    root.dir("projects/app/.git/modules/lib");
    root.file("home/.ssh/id_ed25519");
    root.file("home/.claude.json");
    root.file("home/.cargo/credentials.toml");
    root.dir("home/.cargo/bin");
    root.dir("home/.local/bin");
    root.dir("data/worktrees");
    let claude = root.file("home/.local/share/claude/versions/2.1.0");
    let setup = root.setup("HOME/.local/bin:HOME/.cargo/bin:HOME:.:relative:/usr/bin");
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Require,
        line(&claude, &project),
        &Root::outer_env(),
    );
    let line = line.unwrap();
    assert_eq!(line.program, setup.helper);
    insta::assert_snapshot!(root.show(&line));
    // The whole git folder is read-only: nothing in it needs making.
    assert!(!project.join(".git/hooks").exists());
}

#[test]
fn a_worker_reads_its_git_folder_behind_a_proxy() {
    let root = Root::new("worker");
    let common = root.dir("projects/app/.git");
    root.file("projects/app/.git/config");
    let own = root.dir("projects/app/.git/worktrees/w1");
    let worktree = root.dir("data/worktrees/app/t/w1");
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", own.display()),
    )
    .unwrap();
    fs::write(
        own.join("gitdir"),
        format!("{}\n", worktree.join(".git").display()),
    )
    .unwrap();
    fs::write(own.join("commondir"), "../..\n").unwrap();
    let socket = root.file("data/proxy/w1.sock");
    let bundle = root.file("data/proxy/ca.pem");
    let setup = root.setup("/usr/bin");
    let mut profile = profile(&worktree);
    profile.read.push(common);
    profile.network = ProfileNetwork::Proxy {
        address: socket.display().to_string(),
        ca_bundle: Some(bundle),
        variables: vec![("GH_TOKEN".into(), "ovra-key-github".into())],
    };
    profile.work_env = Some(WorkEnv {
        port: 41010,
        worktree_root: worktree.clone(),
        main_root: root.0.join("projects/app"),
    });
    let plan = Plan::new(&setup, &profile).unwrap();
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Try,
        line(Path::new("/bin/sh"), &worktree),
        &Root::outer_env(),
    );
    insta::assert_snapshot!(root.show(&line.unwrap()));
    // Its git folder stays read-only with the rest of the repository's.
    assert!(!own.join("config.worktree").exists());
}

/// The folder `plan` binds at `~/.npm`.
fn npm_cache(plan: &Plan) -> PathBuf {
    let found = plan.mounts.iter().find_map(|m| match m {
        Mount::Private { from, at } if at.ends_with(".npm") => Some(from.clone()),
        _ => None,
    });
    found.unwrap()
}

#[test]
fn the_work_dirs_of_one_project_share_its_package_caches() {
    let root = Root::new("caches");
    root.dir("home/.npm");
    let setup = root.setup("/usr/bin");
    let main = root.dir("projects/b-c");
    let worktree = root.dir("data/worktrees/p1/t/w1");
    let other = root.dir("projects/b_c");
    let of = |dir: &Path, project: Option<&str>| {
        let mut profile = profile(dir);
        profile.project = project.map(|p| ProjectId(p.into()));
        npm_cache(&Plan::new(&setup, &profile).unwrap())
    };
    let shared = of(&main, Some("p1"));
    assert_eq!(of(&worktree, Some("p1")), shared);
    assert!(shared.starts_with(&setup.caches));
    assert_ne!(of(&other, Some("p2")), shared);
    // Without a project, each folder has its own, even where their paths
    // differ only in punctuation.
    assert_ne!(of(&main, None), of(&other, None));
    assert_ne!(of(&main, None), shared);
}

#[test]
fn a_git_file_that_points_elsewhere_gets_nothing_writable() {
    let root = Root::new("forged");
    let common = root.dir("projects/app/.git");
    let elsewhere = root.dir("projects/app/.git/worktrees/other");
    let worktree = root.dir("data/worktrees/app/t/w1");
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", elsewhere.display()),
    )
    .unwrap();
    // `other` points back at another worktree, not this one.
    fs::write(elsewhere.join("gitdir"), "/somewhere/else/.git\n").unwrap();
    let mut profile = profile(&worktree);
    profile.read.push(common);
    let plan = Plan::new(&root.setup("/usr/bin"), &profile).unwrap();
    assert!(!plan.writable.contains(&elsewhere));
    assert!(plan.mounts.contains(&Mount::Ro(worktree.join(".git"))));
}

#[test]
fn the_home_folder_and_its_ancestors_are_never_a_session_folder() {
    let root = Root::new("home");
    let setup = root.setup("/usr/bin");
    for dir in [setup.home.clone(), root.0.clone(), PathBuf::from("/")] {
        let err = Plan::new(&setup, &profile(&dir)).unwrap_err();
        assert!(
            err.message.contains("holds the home folder"),
            "{}",
            err.message
        );
        let mut read = profile(&root.dir("project"));
        read.read.push(dir);
        assert!(Plan::new(&setup, &read).is_err());
    }
}

#[test]
fn a_program_in_the_home_folder_brings_its_own_folder_only() {
    let root = Root::new("program");
    let setup = root.setup("/usr/bin");
    let plan = Plan::new(&setup, &profile(&root.dir("project"))).unwrap();
    let home = &setup.home;
    let package = home.join(".npm-global/lib/node_modules/claude/cli.js");
    assert_eq!(plan.program_root(&package), package.parent().unwrap());
    for alone in [
        home.join(".local/bin/claude"),
        home.join("claude"),
        home.join("bin/claude"),
    ] {
        assert_eq!(plan.program_root(&alone), alone);
    }
    assert_eq!(
        plan.program_root(Path::new("/usr/bin/claude")),
        Path::new("/usr/bin/claude")
    );
    assert!(OsStr::new("x") != plan.path);
}

/// A build next to the helper in the home folder (`target/debug` of a
/// checkout there): the program's own folder already holds the helper.
#[test]
fn a_program_in_the_helpers_own_folder_runs() {
    let root = Root::new("program-by-helper");
    let mut setup = root.setup("/usr/bin");
    setup.helper = root.file("home/work/ovra/target/debug/ovra");
    let program = root.file("home/work/ovra/target/debug/fake-lsp");
    let project = root.dir("project");
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Require,
        line(&program, &project),
        &Root::outer_env(),
    );
    let shown = root.show(&line.unwrap());
    assert!(shown.contains("--ro-bind ROOT/home/work/ovra/target/debug\n"));
    assert!(!shown.contains("--ro-bind ROOT/home/work/ovra/target/debug/ovra\n"));
}

#[test]
fn ovra_data_inside_the_project_stays_hidden() {
    let root = Root::new("data-inside");
    let project = root.dir("project");
    root.file("project/data/worktrees/w/CLAUDE.md");
    let mut setup = root.setup("/usr/bin");
    setup.hidden = vec![project.join("data")];
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    assert_eq!(
        plan.mounts.last(),
        Some(&Mount::Tmpfs(project.join("data")))
    );
    assert!(
        !plan
            .mounts
            .iter()
            .any(|m| matches!(m, Mount::Rw(p) if p.starts_with(project.join("data"))))
    );
}

#[test]
fn ovra_data_inside_a_folder_read_besides_stays_hidden() {
    let root = Root::new("data-in-read");
    let project = root.dir("project");
    let other = root.dir("other");
    root.file("other/data/store.db");
    let mut setup = root.setup("/usr/bin");
    setup.hidden = vec![other.join("data")];
    let mut read = profile(&project);
    read.read.push(other.clone());
    let plan = Plan::new(&setup, &read).unwrap();
    let bound = plan
        .mounts
        .iter()
        .position(|m| *m == Mount::Ro(other.clone()));
    let hidden = plan
        .mounts
        .iter()
        .rposition(|m| *m == Mount::Tmpfs(other.join("data")));
    assert!(
        matches!((bound, hidden), (Some(b), Some(h)) if h > b),
        "{:?}",
        plan.mounts
    );
}

#[test]
fn a_mount_that_would_cover_an_earlier_one_fails_the_plan() {
    let secret = Mount::Null("/h/.cargo/credentials".into());
    let cover = Mount::Ro("/h/.cargo".into());
    assert!(nothing_lost(&[cover.clone(), secret.clone()]).is_ok());
    assert!(nothing_lost(&[secret.clone(), cover.clone()]).is_err());
    assert!(nothing_lost(&[secret.clone(), cover, secret]).is_ok());
}

#[test]
fn claude_settings_are_never_a_session_folder() {
    let root = Root::new("claude-dir");
    let setup = root.setup("/usr/bin");
    let inside = root.dir("home/.claude/agents");
    assert!(Plan::new(&setup, &profile(&inside)).is_err());
    let mut write = profile(&root.dir("project"));
    write.write.push(root.file("home/.claude.json"));
    assert!(Plan::new(&setup, &write).is_err());
    // Not even for a profile that names no agent state.
    let mut stateless = profile(&inside);
    stateless.agent_state = None;
    assert!(Plan::new(&setup, &stateless).is_err());
    // Nor other agents' settings, whichever provider the session runs.
    for other in ["home/.codex", "home/.gemini/extensions"] {
        assert!(Plan::new(&setup, &profile(&root.dir(other))).is_err());
        let mut write = profile(&root.dir("project"));
        write.write.push(root.dir(other));
        assert!(Plan::new(&setup, &write).is_err(), "{other}");
    }
}

#[test]
fn an_agent_profile_without_agent_state_gets_none_of_claudes() {
    let root = Root::new("stateless");
    let project = root.dir("projects/app");
    root.file("home/.claude/.credentials.json");
    root.file("home/.claude.json");
    let setup = root.setup("/usr/bin");
    let mut profile = profile(&project);
    profile.agent_state = None;
    let plan = Plan::new(&setup, &profile).unwrap();
    let home = root.0.join("home");
    let shows = |path: &Path| {
        plan.mounts.iter().any(|m| match m {
            Mount::Ro(p) | Mount::Rw(p) | Mount::Tmpfs(p) => p.starts_with(path),
            _ => false,
        })
    };
    assert!(!shows(&home.join(".claude")));
    assert!(!shows(&home.join(".claude.json")));
    let mut outer_env = Root::outer_env();
    outer_env.extend(["ANTHROPIC_API_KEY", "OVRA_FAKE_CLAUDE_FIXTURE"].map(OsString::from));
    let line = plan
        .line(
            Path::new("/usr/bin/bwrap"),
            &setup.helper,
            Landlock::Try,
            line(Path::new("/bin/sh"), &project),
            &outer_env,
        )
        .unwrap();
    for name in ["ANTHROPIC_API_KEY", "OVRA_FAKE_CLAUDE_FIXTURE"] {
        assert!(removed(&line.env, &name.into()), "{name}");
    }
    assert!(line.args.iter().all(|a| a != "CLAUDE_CODE_USE_BEDROCK"));
}

#[test]
fn an_accounts_own_folder_comes_back_instead_of_the_default_one() {
    let root = Root::new("account");
    let project = root.dir("projects/app");
    root.file("home/.claude/.credentials.json");
    root.file("home/.claude.json");
    let work = root.dir("home/.claude-work");
    root.file("home/.claude-work/.credentials.json");
    root.file("home/.claude-work/.claude.json");
    root.dir("home/.claude-other");
    // The link the user typed is in the hidden home folder; claude is
    // pointed at the folder itself.
    std::os::unix::fs::symlink(&work, root.0.join("home/work-link")).unwrap();
    let setup = root.setup("/usr/bin");
    let mut profile = profile(&project);
    profile.agent_state = claude(Some(root.0.join("home/work-link")));
    let plan = Plan::new(&setup, &profile).unwrap();
    let home = root.0.join("home");
    let shown = |path: &Path| {
        plan.mounts.iter().any(|m| match m {
            Mount::Ro(p) | Mount::Rw(p) => path.starts_with(p),
            _ => false,
        })
    };
    assert!(plan.mounts.contains(&Mount::Ro(work.clone())));
    assert!(plan.mounts.contains(&Mount::Rw(work.join(".claude.json"))));
    assert!(
        plan.mounts
            .contains(&Mount::Rw(work.join(".credentials.json")))
    );
    assert!(
        plan.mounts
            .contains(&Mount::Tmpfs(work.join("shell-snapshots")))
    );
    assert!(!shown(&home.join(".claude")));
    assert!(!shown(&home.join(".claude.json")));
    assert!(!shown(&home.join(".claude-other")));
    let line = plan
        .line(
            Path::new("/usr/bin/bwrap"),
            &setup.helper,
            Landlock::Try,
            line(Path::new("/bin/sh"), &project),
            &Root::outer_env(),
        )
        .unwrap();
    let set: Vec<_> = line
        .env
        .iter()
        .filter(|(n, _)| n == "CLAUDE_CONFIG_DIR")
        .collect();
    assert_eq!(
        set.last().and_then(|(_, v)| v.as_deref()),
        Some(work.as_os_str())
    );
    assert!(
        line.args
            .windows(2)
            .any(|w| w[0] == "--env" && w[1] == "CLAUDE_CONFIG_DIR")
    );

    // A pod gets no account at all.
    let mut pod = profile.clone();
    pod.kind = ovra_core::services::ProfileKind::Pod;
    let pod = Plan::new(&setup, &pod).unwrap();
    assert!(!pod.mounts.contains(&Mount::Ro(work.clone())));
    assert_eq!(pod.agent_state, None);

    // And the agent cannot write it as a session folder.
    let mut write = profile.clone();
    write.write.push(work.join("agents"));
    fs::create_dir_all(work.join("agents")).unwrap();
    assert!(Plan::new(&setup, &write).is_err());
}

#[test]
fn an_account_folder_must_be_a_claude_folder_right_in_the_home_folder() {
    let root = Root::new("account-bad");
    let project = root.dir("home/projects/app");
    root.dir("home/.ssh");
    root.dir("home/.mozilla");
    root.dir("home/.claude");
    root.dir("home/projects/app/.claude-x");
    root.dir("home/tools/.claude-work");
    root.dir("elsewhere/.claude-work");
    let setup = root.setup("/usr/bin");
    let refused = |dir: PathBuf| {
        let mut profile = profile(&project);
        profile.agent_state = claude(Some(dir));
        Plan::new(&setup, &profile).err().map(|e| e.message)
    };
    let home = root.0.join("home");
    let says = |dir: PathBuf, what: &str| {
        let message = refused(dir).unwrap_or_default();
        assert!(message.contains(what), "{message}");
    };
    says(home.join(".claude-missing"), "does not exist");
    let right_in_home = "right in the home folder";
    for dir in [
        home.clone(),
        home.join(".ssh"),
        home.join(".mozilla"),
        home.join(".claude"),
        home.join("projects"),
        home.join("projects/app/.claude-x"),
        home.join("tools/.claude-work"),
        root.0.join("elsewhere/.claude-work"),
    ] {
        says(dir, right_in_home);
    }
    root.file("home/.claude-file");
    says(home.join(".claude-file"), "not a folder");
}

#[test]
fn no_session_writes_any_accounts_claude_state() {
    let root = Root::new("account-write");
    let setup = root.setup("/usr/bin");
    let work = root.dir("home/.claude-work");
    let inside_default = root.dir("home/.claude/agents");
    let project = root.dir("projects/app");
    // With an account set, the default account's folder stays protected.
    let mut account = profile(&inside_default);
    account.agent_state = claude(Some(work.clone()));
    assert!(Plan::new(&setup, &account).is_err());
    let mut state = profile(&project);
    state.agent_state = claude(Some(work.clone()));
    state.write.push(root.file("home/.claude.json"));
    assert!(Plan::new(&setup, &state).is_err());
    // And a default-account session cannot work in an account's folder.
    assert!(Plan::new(&setup, &profile(&work)).is_err());
    let mut write = profile(&project);
    write.write.push(root.dir("home/.claude-work/agents"));
    assert!(Plan::new(&setup, &write).is_err());
}

#[test]
fn path_entries_inside_the_project_and_nested_repositories() {
    let root = Root::new("nested");
    let project = root.dir("home/project");
    root.dir("home/project/node_modules/.bin");
    root.file("home/project/vendor/lib/.git/config");
    let path = format!("{}/node_modules/.bin:/usr/bin", project.display());
    let mut setup = root.setup("/usr/bin");
    setup.path = path.into();
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Try,
        line(Path::new("/bin/sh"), &project),
        &Root::outer_env(),
    );
    assert!(line.is_ok(), "{:?}", line.err());
    assert!(
        plan.mounts
            .contains(&Mount::Ro(project.join("vendor/lib/.git")))
    );
}

#[test]
fn a_missing_ovra_folder_is_made_and_kept_read_only() {
    let root = Root::new("ovra-dir");
    let project = root.dir("project");
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &[".claude", ".ovra"],
    };
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    assert!(project.join(".ovra").is_dir());
    assert!(plan.mounts.contains(&Mount::Ro(project.join(".ovra"))));
    assert!(plan.temporary.contains(&project.join(".ovra")));
}

#[test]
fn missing_protected_files_are_made_empty_and_kept_read_only_for_the_session() {
    let root = Root::new("files-made");
    let project = root.dir("project");
    root.file("project/AGENTS.md");
    std::fs::write(project.join(".envrc"), "use flake").unwrap();
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &[
            ".mcp.json",
            "**/CLAUDE.md",
            "**/AGENTS.md",
            ".envrc",
            ".worktreeinclude",
        ],
    };
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    for name in [".mcp.json", "CLAUDE.md", ".worktreeinclude"] {
        let path = project.join(name);
        assert_eq!(std::fs::read(&path).unwrap(), b"", "{name}");
        assert!(plan.mounts.contains(&Mount::Ro(path)), "{name}");
    }
    // Only what was missing and is still empty goes again; what the list
    // does not name is never made.
    assert_eq!(
        plan.temporary,
        [
            project.join("CLAUDE.md"),
            project.join(".mcp.json"),
            project.join(".worktreeinclude")
        ]
    );
    assert!(!project.join("CLAUDE.local.md").exists());
    assert!(plan.mounts.contains(&Mount::Ro(project.join(".envrc"))));
}

#[test]
fn hidden_folders_inside_each_other_are_hidden_once() {
    let root = Root::new("hidden-nested");
    let project = root.dir("project");
    root.dir("data");
    let mut setup = root.setup("/usr/bin");
    // Ovra's data folder in the temporary folder, which is hidden too.
    setup.hidden = vec![root.0.join("data"), root.0.clone(), PathBuf::from("/tmp")];
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Try,
        line(Path::new("/bin/sh"), &project),
        &Root::outer_env(),
    );
    assert!(line.is_ok(), "{:?}", line.err());
}

fn proxied(root: &Root, work_dir: &Path) -> SandboxProfile {
    let mut profile = profile(work_dir);
    profile.network = ProfileNetwork::Proxy {
        address: root.file("data/proxy/s.sock").display().to_string(),
        ca_bundle: None,
        variables: Vec::new(),
    };
    profile
}

#[test]
fn a_server_pod_listens_in_its_own_network_and_writes_its_pod_folder() {
    let root = Root::new("pod");
    let project = root.dir("projects/app");
    let pod = root.dir("data/pods/p1");
    let setup = root.setup("/usr/bin");
    // Claude's login and state: none of it is shown to a pod.
    root.file("home/.claude/.credentials.json");
    root.file("home/.claude/history.jsonl");
    root.file("home/.claude.json");
    let mut profile = proxied(&root, &project);
    profile.write.push(pod.clone());
    profile.expose = vec![5173, 8080];
    profile.kind = ProfileKind::Pod;
    let plan = Plan::new(&setup, &profile).unwrap();
    let mut outer_env = Root::outer_env();
    outer_env
        .extend(["ANTHROPIC_API_KEY", "CLAUDE_CODE_USE_BEDROCK", "AWS_REGION"].map(OsString::from));
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Require,
        CommandLine {
            program: setup.helper.clone(),
            args: vec!["--ovra-pod".into(), pod.into()],
            env: Vec::new(),
            cwd: project.clone(),
        },
        &outer_env,
    );
    insta::assert_snapshot!(root.show(&line.unwrap()));
    // `claude`'s folder is neither made nor bound for a pod.
    assert!(!root.0.join("home/.claude/projects").exists());
    // The protected folders it made stay: an agent may have bound them since.
    // The empty files it made go: they would show in git status.
    assert!(project.join(".claude").is_dir());
    assert_eq!(plan.temporary, [project.join("CLAUDE.md")]);
    assert!(plan.record.is_some());
}

#[test]
fn the_agent_browser_gets_its_profile_folder_and_none_of_claudes_state() {
    let root = Root::new("browser");
    let folder = root.dir("tmp/ovra-browser-1");
    let setup = root.setup("/usr/bin");
    // Claude's login and state, and the home folder's tools: none of it is
    // shown to a browser that runs web pages without its own sandbox.
    root.file("home/.claude/.credentials.json");
    root.file("home/.claude/history.jsonl");
    root.file("home/.claude.json");
    root.file("home/.gitconfig");
    root.dir("home/.cargo/bin");
    let mut profile = proxied(&root, &folder);
    profile.kind = ProfileKind::Browser;
    let plan = Plan::new(&setup, &profile).unwrap();
    let mut outer_env = Root::outer_env();
    outer_env
        .extend(["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN", "AWS_REGION"].map(OsString::from));
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Require,
        line(Path::new("/bin/sh"), &folder),
        &outer_env,
    );
    let shown = root.show(&line.unwrap());
    insta::assert_snapshot!(shown);
    // The profile folder's own protected `.claude` is an empty placeholder;
    // `= None` lines are variables the line removes.
    let kept: String = shown.lines().filter(|l| !l.ends_with("= None")).collect();
    for hidden in [
        "home/.claude",
        ".claude.json",
        ".gitconfig",
        "home/.cargo",
        "ANTHROPIC",
        "CLAUDE_CODE_OAUTH",
        "AWS_",
    ] {
        assert!(
            !kept.contains(hidden),
            "{hidden} reaches the browser:\n{shown}"
        );
    }
    assert!(!root.0.join("home/.claude/projects").exists());
}

#[test]
fn an_agent_forwards_its_servers_ports_through_the_proxy() {
    let root = Root::new("forward");
    let project = root.dir("projects/app");
    let setup = root.setup("/usr/bin");
    let mut profile = proxied(&root, &project);
    profile.forward = vec![8080, 5173, 8080];
    let plan = Plan::new(&setup, &profile).unwrap();
    let line = plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Require,
        line(Path::new("/bin/sh"), &project),
        &Root::outer_env(),
    );
    insta::assert_snapshot!(root.show(&line.unwrap()));
}

#[test]
fn ports_a_sandbox_cannot_keep_to_itself_are_refused() {
    let root = Root::new("ports");
    let project = root.dir("project");
    let setup = root.setup("/usr/bin");
    let refused = |profile: &SandboxProfile| Plan::new(&setup, profile).unwrap_err().message;
    let mut open = profile(&project);
    open.forward = vec![5173];
    assert_eq!(
        refused(&open),
        "forwarding ports to servers needs the session's netproxy"
    );
    open.network = ProfileNetwork::Blocked;
    assert!(refused(&open).contains("needs the session's netproxy"));
    let mut pod = profile(&project);
    pod.expose = vec![5173];
    pod.network = ProfileNetwork::Blocked;
    assert_eq!(refused(&pod), "only a server pod exposes ports");
    pod.network = ProfileNetwork::Open;
    pod.kind = ProfileKind::Pod;
    assert!(refused(&pod).contains("needs a network of its own"));
    pod.network = ProfileNetwork::Blocked;
    assert!(Plan::new(&setup, &pod).is_ok());
    let mut proxy = proxied(&root, &project);
    proxy.forward = vec![PROXY_PORT];
    assert!(refused(&proxy).contains("port 3128"));
    proxy.forward = vec![0];
    assert!(refused(&proxy).contains("port 0"));
    proxy.forward = vec![5173];
    proxy.expose = vec![5173];
    proxy.kind = ProfileKind::Pod;
    assert!(refused(&proxy).contains("both exposed and forwarded"));
}

mod ext;
mod server;

#[test]
fn a_research_session_sees_the_project_read_only_and_makes_nothing_in_it() {
    let root = Root::new("research");
    let project = root.dir("project");
    root.file("project/src/main.rs");
    root.file("project/data/worktrees/w/CLAUDE.md");
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &[".claude", ".ovra", ".mcp.json"],
    };
    setup.hidden = vec![project.join("data")];
    let mut profile = profile(&project);
    profile.work_dir_read_only = true;
    let plan = Plan::new(&setup, &profile).unwrap();
    assert!(plan.mounts.contains(&Mount::Ro(project.clone())));
    assert!(!plan.writable.iter().any(|w| w.starts_with(&project)));
    assert!(!plan.mounts.iter().any(
        |m| matches!(m, Mount::Rw(p) | Mount::Private { at: p, .. } if p.starts_with(&project))
    ));
    // Ovra's data folder inside it stays hidden.
    assert!(plan.mounts.contains(&Mount::Tmpfs(project.join("data"))));
    // No protected folder or file was made for it.
    assert!(!project.join(".claude").exists());
    assert!(!project.join(".ovra").exists());
    assert!(!project.join(".mcp.json").exists());
    assert!(plan.temporary.is_empty());
}

#[test]
fn every_folder_made_is_on_the_protected_list() {
    for name in super::FOLDERS_MADE {
        assert!(
            ovra_core::protected::PROTECTED_IN_WORK_DIR.contains(&name),
            "{name} is made only when it is protected"
        );
    }
}

#[test]
fn git_status_leaves_out_exactly_the_files_made() {
    // The git panel hides these while they are empty; one made but not
    // listed would show up for "Commit all".
    assert_eq!(super::FILES_MADE, ovra_core::protected::PLACEHOLDERS);
}

fn config_sock(root: &Root) -> PathBuf {
    root.0.join("home/.layered/agent.sock")
}

/// An agent that writes lock files next to its state, as Gemini does.
const LAYERED: ProviderLists = ProviderLists {
    name: "Layered",
    home_dir: ".layered",
    state_file: ".layered.json",
    config_var: "LAYERED_HOME",
    private: &["tmp", "projects.json", "state.sqlite", "state.sqlite-wal"],
    in_place: &["tmp"],
    files: &["oauth_creds.json"],
    layered: true,
    files_made: &[],
    projects: "tmp",
    project_memory: "memory",
    env: &[],
    windows_env: &[],
    fixture_var: "OVRA_FAKE_LAYERED",
};

#[test]
fn a_layered_config_folder_is_private_with_its_entries_bound_back() {
    let root = Root::new("layered");
    let project = root.dir("projects/app");
    let config = root.dir("home/.layered");
    root.file("home/.layered/settings.json");
    root.file("home/.layered/oauth_creds.json");
    root.file("home/.layered/projects.json");
    root.file("home/.layered/credentials.json");
    // A database whose write-ahead log is gone stays out as a whole.
    root.file("home/.layered/state.sqlite");
    std::os::unix::net::UnixListener::bind(config_sock(&root)).unwrap();
    root.file("home/.layered/tmp/old-chat.json");
    root.dir("home/.layered/extensions");
    std::os::unix::fs::symlink(root.dir("home/.ssh"), config.join("keys")).unwrap();
    let setup = root.setup("/usr/bin");
    let mut profile = profile(&project);
    profile.agent_state = Some(AgentState {
        lists: &LAYERED,
        config_dir: None,
    });
    let plan = Plan::new(&setup, &profile).unwrap();
    let under: Vec<&Mount> = plan
        .mounts
        .iter()
        .filter(|m| match m {
            Mount::Ro(p) | Mount::Rw(p) | Mount::Tmpfs(p) | Mount::Null(p) => {
                p.starts_with(&config) && !p.starts_with(config.join("tmp"))
            }
            Mount::Private { .. } => false,
        })
        .collect();
    assert_eq!(
        under,
        [
            &Mount::Tmpfs(config.clone()),
            &Mount::Ro(config.join("extensions")),
            &Mount::Ro(config.join("settings.json")),
            &Mount::Rw(config.join("oauth_creds.json")),
        ]
    );
    assert!(plan.writable.contains(&config));
    // The chats of other folders stay out; this folder's own come back.
    assert!(!plan.mounts.contains(&Mount::Tmpfs(config.join("tmp"))));
    assert!(plan.mounts.iter().all(|m| match m {
        Mount::Ro(p) | Mount::Rw(p) => !p.starts_with(config.join("tmp/old-chat.json")),
        _ => true,
    }));
    plan.line(
        Path::new("/usr/bin/bwrap"),
        &setup.helper,
        Landlock::Try,
        line(Path::new("/bin/sh"), &project),
        &Root::outer_env(),
    )
    .unwrap();
}

#[test]
fn a_linked_repositorys_copy_is_writable_with_the_same_protected_paths() {
    let root = Root::new("more-work-dirs");
    let main = root.dir("data/worktrees/app/t1/solo");
    let linked = root.dir("data/worktrees/api/t1/solo");
    root.file("data/worktrees/api/t1/solo/.claude/settings.json");
    root.file("data/worktrees/api/t1/solo/docs/CLAUDE.md");
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &[".claude", "**/CLAUDE.md", ".ovra"],
    };
    let mut profile = profile(&main);
    profile.more_work_dirs.push(linked.clone());
    let plan = Plan::new(&setup, &profile).unwrap();
    assert!(plan.mounts.contains(&Mount::Rw(linked.clone())));
    for path in [".claude", "docs/CLAUDE.md", ".ovra", "CLAUDE.md"] {
        let path = linked.join(path);
        assert!(plan.mounts.contains(&Mount::Ro(path.clone())), "{path:?}");
    }
    // Made in both copies, and gone again with the session.
    assert!(plan.temporary.contains(&main.join(".ovra")));
    assert!(plan.temporary.contains(&linked.join(".ovra")));
    // Each protected path comes after the folder it is in.
    let at = |m: &Mount| plan.mounts.iter().position(|x| x == m).unwrap();
    assert!(at(&Mount::Rw(linked.clone())) < at(&Mount::Ro(linked.join(".claude"))));
}

#[test]
fn more_work_dirs_that_overlap_or_are_not_an_agents_are_refused() {
    let root = Root::new("more-overlap");
    let main = root.dir("work/app");
    let inside = root.dir("work/app/sub");
    let outer = root.dir("work");
    let other = root.dir("other");
    let setup = root.setup("/usr/bin");
    for dir in [&inside, &outer, &main] {
        let mut profile = profile(&main);
        profile.more_work_dirs.push(dir.clone());
        let err = Plan::new(&setup, &profile).unwrap_err();
        assert!(err.message.contains("overlap"), "{}", err.message);
    }
    let mut twice = profile(&main);
    twice.more_work_dirs = vec![other.clone(), other.clone()];
    assert!(Plan::new(&setup, &twice).is_err());
    let mut research = profile(&main);
    research.work_dir_read_only = true;
    research.more_work_dirs.push(other.clone());
    assert!(Plan::new(&setup, &research).is_err());
    let mut pod = profile(&main);
    pod.kind = ovra_core::services::ProfileKind::Pod;
    pod.agent_state = None;
    pod.more_work_dirs.push(other.clone());
    assert!(Plan::new(&setup, &pod).is_err());
    let mut missing = profile(&main);
    missing.more_work_dirs.push(root.0.join("nowhere"));
    assert!(Plan::new(&setup, &missing).is_err());
}

#[test]
fn the_login_shells_path_brings_only_toolchains_from_the_home_folder() {
    let root = Root::new("login-path");
    let project = root.dir("project");
    let home = root.0.join("home");
    let nvm = root.dir("home/.nvm/versions/node/v22.1.0/bin");
    let npmrc = root.file("home/.nvm/versions/node/v22.1.0/etc/npmrc");
    let volta = root.dir("home/.volta/bin");
    let bun = root.dir("home/.bun/bin");
    let docker = root.dir("home/.docker/bin");
    let scripts = root.dir("home/scripts");
    let local = root.dir("home/.local/bin");
    let mut setup = root.setup("/usr/bin:HOME/.local/bin");
    let shell = [
        nvm.clone(),
        volta.clone(),
        bun.clone(),
        docker.clone(),
        scripts.clone(),
        home.join(".deno/bin"),
        PathBuf::from("/opt/tools/bin"),
        PathBuf::from("relative/bin"),
        home.clone(),
        PathBuf::from("/usr/bin"),
    ];
    setup.login_path = Some(std::env::join_paths(&shell).unwrap());
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    let want = [
        nvm.clone(),
        volta.clone(),
        bun.clone(),
        PathBuf::from("/opt/tools/bin"),
        PathBuf::from("/usr/bin"),
        local.clone(),
    ];
    assert_eq!(plan.path, std::env::join_paths(&want).unwrap());
    // Each toolchain whole, read-only; npm's global config covered.
    for bound in [
        nvm.parent().unwrap(),
        &home.join(".volta"),
        &home.join(".bun"),
    ] {
        assert!(
            plan.mounts.contains(&Mount::Ro(bound.to_path_buf())),
            "{bound:?}"
        );
    }
    assert!(plan.mounts.contains(&Mount::Null(npmrc)));
    // Ovra's own entries still bound as before; the shell's others not at all.
    assert!(plan.mounts.contains(&Mount::Ro(local)));
    let binds = |p: &Path| {
        plan.mounts
            .iter()
            .any(|m| matches!(m, Mount::Ro(b) | Mount::Rw(b) if b.starts_with(p)))
    };
    assert!(!binds(&docker));
    assert!(!binds(&home.join(".docker")));
    assert!(!binds(&scripts));
}

#[test]
fn npms_global_config_reads_empty_in_every_bound_node_version() {
    let root = Root::new("npmrc");
    let project = root.dir("project");
    let home = root.0.join("home");
    let v20 = root.file("home/.nvm/versions/node/v20.0.0/etc/npmrc");
    let v22 = root.file("home/.nvm/versions/node/v22.1.0/etc/npmrc");
    let volta = root.file("home/.volta/tools/image/node/22.1.0/etc/npmrc");
    root.dir("home/.nvm/versions/node/v22.1.0/bin");
    root.dir("home/.volta/bin");
    let pyenv = root.dir("home/.pyenv/shims");
    let mut setup = root.setup("/usr/bin");
    setup.toolchains.push(home.join(".nvm"));
    let shell = [
        home.join(".nvm/versions/node/v22.1.0/bin"),
        home.join(".volta/bin"),
        pyenv.clone(),
    ];
    setup.login_path = Some(std::env::join_paths(&shell).unwrap());
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    for npmrc in [v20, v22, volta] {
        assert!(
            plan.mounts.contains(&Mount::Null(npmrc.clone())),
            "{npmrc:?}"
        );
    }
    assert!(plan.mounts.contains(&Mount::Ro(home.join(".pyenv"))));
    let want = shell.iter().cloned().chain([PathBuf::from("/usr/bin")]);
    assert_eq!(plan.path, std::env::join_paths(want).unwrap());
}

#[test]
fn a_toolchain_name_that_links_elsewhere_in_the_home_folder_brings_nothing() {
    let root = Root::new("toolchain-link");
    let project = root.dir("project");
    let home = root.0.join("home");
    root.dir("home/.config/v/bin");
    root.file("home/.config/v/token");
    std::os::unix::fs::symlink(home.join(".config/v"), home.join(".volta")).unwrap();
    let mut setup = root.setup("/usr/bin");
    setup.login_path = Some(home.join(".volta/bin").into_os_string());
    let plan = Plan::new(&setup, &profile(&project)).unwrap();
    assert_eq!(plan.path, OsString::from("/usr/bin"));
    let config = home.join(".config");
    assert!(
        !plan
            .mounts
            .iter()
            .any(|m| matches!(m, Mount::Ro(b) | Mount::Rw(b) if b.starts_with(&config)))
    );
}

#[test]
fn the_task_copies_are_read_only_in_the_project_and_a_copy_is_its_workers_own() {
    let root = Root::new("copies");
    let project = root.dir("project");
    let copy = root.dir("project/.ovra-copies/t1/agent");
    root.file("project/.ovra-copies/t1/agent/docs/CLAUDE.md");
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &[".ovra", ".ovra-copies", "**/CLAUDE.md"],
    };
    let direct = Plan::new(&setup, &profile(&project)).unwrap();
    assert!(
        direct
            .mounts
            .contains(&Mount::Ro(project.join(".ovra-copies")))
    );
    // Nothing inside is looked for: the folder is read-only as a whole.
    assert!(
        !direct
            .mounts
            .contains(&Mount::Ro(copy.join("docs/CLAUDE.md")))
    );
    let worker = Plan::new(&setup, &profile(&copy)).unwrap();
    assert!(!worker.mounts.contains(&Mount::Ro(copy.clone())));
    assert!(
        worker
            .mounts
            .contains(&Mount::Ro(copy.join("docs/CLAUDE.md")))
    );
}

fn grant(path: &Path, write: bool) -> ovra_core::protocol::agents::BoundaryGrant {
    ovra_core::protocol::agents::BoundaryGrant {
        path: path.display().to_string(),
        write,
    }
}

#[test]
fn a_written_grant_is_bound_with_copies_read_only_and_never_holds_a_repository() {
    let root = Root::new("grant-write");
    let setup = root.setup("/usr/bin");
    let project = root.dir("project");
    let out = root.dir("home/out");
    root.dir("home/out/app/.ovra-copies/t1");
    let read = root.dir("home/datasets");
    let mut given = profile(&project);
    given.grants = vec![grant(&out, true), grant(&read, false)];
    let plan = Plan::new(&setup, &given).unwrap();
    assert!(plan.mounts.contains(&Mount::Rw(out.clone())));
    assert!(plan.mounts.contains(&Mount::Ro(read)));
    assert!(
        plan.mounts
            .contains(&Mount::Ro(out.join("app/.ovra-copies")))
    );
    // A repository's hooks would run as the person: not in one, nor
    // holding one.
    root.dir("home/code/other/.git/hooks");
    for path in [root.0.join("home/code"), root.dir("home/code/other/src")] {
        let mut given = profile(&project);
        given.grants = vec![grant(&path, true)];
        assert!(Plan::new(&setup, &given).is_err(), "{}", path.display());
    }
}

#[test]
fn a_grant_never_reaches_keys_ovras_data_or_what_runs_as_the_person() {
    let root = Root::new("grant-refused");
    let setup = root.setup("/usr/bin");
    let project = root.dir("project");
    root.dir("home/.config/gh");
    root.dir("home/.local/bin");
    root.dir("home/.ssh");
    root.dir("data/sandbox-caches");
    root.dir("home/link-target");
    root.dir("home/.claude-work");
    root.file("home/dotfiles/zshrc");
    std::os::unix::fs::symlink(root.0.join("home/.ssh"), root.0.join("home/keys")).unwrap();
    std::os::unix::fs::symlink(root.0.join("home/.claude-work"), root.0.join("home/work")).unwrap();
    std::os::unix::fs::symlink(
        root.0.join("home/dotfiles/zshrc"),
        root.0.join("home/.zshrc"),
    )
    .unwrap();
    let refused = [
        (root.0.join("home"), false),
        (root.0.join("home/.config"), false),
        (root.0.join("home/keys"), false),
        // An agent's login, read, by name or through a link.
        (root.0.join("home/.claude-work"), false),
        (root.0.join("home/work"), false),
        // Where a linked startup file really is.
        (root.0.join("home/dotfiles"), true),
        (root.0.join("data/sandbox-caches"), false),
        (root.0.clone(), false),
        (root.0.join("home/.local/bin"), true),
        (root.0.join("home/.local"), true),
    ];
    for (path, write) in refused {
        let mut given = profile(&project);
        given.grants = vec![grant(&path, write)];
        assert!(Plan::new(&setup, &given).is_err(), "{}", path.display());
    }
    // Read, what runs as the person is fine; written, a plain folder is.
    for (path, write) in [
        (root.0.join("home/.local/bin"), false),
        (root.0.join("home/link-target"), true),
    ] {
        let mut given = profile(&project);
        given.grants = vec![grant(&path, write)];
        assert!(Plan::new(&setup, &given).is_ok(), "{}", path.display());
    }
}

#[test]
fn a_grant_through_a_link_the_task_or_its_repository_made_is_refused() {
    // The person agrees to "Read <copy>/assets"; a link there would give
    // the task another project instead.
    let root = Root::new("grant-link");
    let setup = root.setup("/usr/bin");
    let project = root.dir("project");
    let main = root.dir("main");
    let other = root.dir("home/code/other-client");
    root.dir("home/code/mine/assets");
    let out = root.dir("srv/out");
    std::os::unix::fs::symlink(&other, project.join("assets")).unwrap();
    std::os::unix::fs::symlink(&other, main.join("assets")).unwrap();
    std::os::unix::fs::symlink(&other, out.join("more")).unwrap();
    let layer = root.dir("data/sandbox-caches/p1");
    std::os::unix::fs::symlink(&other, layer.join("npm")).unwrap();
    let transcripts = root.dir("home/.claude/projects/key");
    std::os::unix::fs::symlink(&other, transcripts.join("assets")).unwrap();
    std::os::unix::fs::symlink(root.0.join("home/code"), project.join("code")).unwrap();
    // The person's own link elsewhere is theirs.
    std::os::unix::fs::symlink(root.0.join("home/code/mine"), root.0.join("home/mine")).unwrap();
    let with_main = |mut given: SandboxProfile| {
        given.work_env = Some(WorkEnv {
            port: 4000,
            worktree_root: project.clone(),
            main_root: main.clone(),
        });
        given
    };
    for path in [
        project.join("assets"),
        project.join("code/other-client"),
        main.join("assets"),
        layer.join("npm"),
        transcripts.join("assets"),
    ] {
        let mut given = with_main(profile(&project));
        given.grants = vec![grant(&path, false)];
        let refused = Plan::new(&setup, &given).err().map(|e| e.to_string());
        assert!(
            refused.as_deref().is_some_and(|e| e.contains("is a link")),
            "{}: {refused:?}",
            path.display()
        );
    }
    // A link in a written grant of the same task.
    let mut given = profile(&project);
    given.grants = vec![grant(&out, true), grant(&out.join("more"), false)];
    let refused = Plan::new(&setup, &given).err().map(|e| e.to_string());
    assert!(refused.is_some_and(|e| e.contains("is a link")));
    let mut given = with_main(profile(&project));
    given.grants = vec![grant(&root.0.join("home/mine/assets"), false)];
    assert!(Plan::new(&setup, &given).is_ok());
}

#[test]
fn a_grant_not_made_yet_gives_nothing_and_fails_no_command() {
    let root = Root::new("grant-missing");
    let setup = root.setup("/usr/bin");
    let project = root.dir("project");
    let missing = root.0.join("opt/sdk");
    let mut given = profile(&project);
    given.grants = vec![grant(&missing, false)];
    let plan = Plan::new(&setup, &given).unwrap();
    assert!(
        !plan
            .mounts
            .iter()
            .any(|m| matches!(m, Mount::Ro(p) | Mount::Rw(p) if p == &missing))
    );
}

#[test]
fn a_worker_writes_its_extension_drafts_under_the_protected_ovra_folder() {
    let root = Root::new("drafts");
    let copy = root.dir("work/copy");
    root.file("work/copy/.ovra/servers.json");
    root.file("work/copy/.ovra/extensions/acme/CLAUDE.md");
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &["**/CLAUDE.md", ".ovra"],
    };
    let drafts = copy.join(".ovra/extensions");
    let mut profile = profile(&copy);
    let plan = Plan::new(&setup, &profile).unwrap();
    assert!(
        !plan.mounts.contains(&Mount::Rw(drafts.clone())),
        "only when asked"
    );
    profile.drafts = true;
    let plan = Plan::new(&setup, &profile).unwrap();
    let at = |m: &Mount| plan.mounts.iter().position(|x| x == m).unwrap();
    // `.ovra` read-only, its drafts folder writable on top, a protected
    // name inside it read-only again.
    assert!(at(&Mount::Ro(copy.join(".ovra"))) < at(&Mount::Rw(drafts.clone())));
    let note = drafts.join("acme/CLAUDE.md");
    assert!(
        at(&Mount::Rw(drafts.clone()))
            < plan
                .mounts
                .iter()
                .rposition(|m| *m == Mount::Ro(note.clone()))
                .unwrap()
    );
    // A research session never gets them.
    let mut research = profile.clone();
    research.work_dir_read_only = true;
    let plan = Plan::new(&setup, &research).unwrap();
    assert!(!plan.mounts.contains(&Mount::Rw(drafts.clone())));
}

#[test]
fn drafts_are_made_when_missing_and_never_through_a_link() {
    let root = Root::new("drafts-made");
    let copy = root.dir("work/copy");
    let elsewhere = root.dir("elsewhere");
    let mut setup = root.setup("/usr/bin");
    setup.protected = Protected {
        work_dir: &[".ovra"],
    };
    let mut first = profile(&copy);
    first.drafts = true;
    let plan = Plan::new(&setup, &first).unwrap();
    let drafts = copy.join(".ovra/extensions");
    assert!(drafts.is_dir());
    assert!(plan.mounts.contains(&Mount::Rw(drafts.clone())));
    // Emptied before `.ovra` when the session ends.
    let at = |p: &Path| plan.temporary.iter().position(|x| x == p).unwrap();
    assert!(at(&drafts) < at(&copy.join(".ovra")));
    // A link in its place: nothing becomes writable.
    let linked = root.dir("work/linked");
    fs::create_dir(linked.join(".ovra")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, linked.join(".ovra/extensions")).unwrap();
    let mut second = profile(&linked);
    second.drafts = true;
    let plan = Plan::new(&setup, &second).unwrap();
    assert!(!plan.mounts.iter().any(|m| matches!(m, Mount::Rw(p) if p.starts_with(&elsewhere) || p.ends_with(".ovra/extensions"))));
}

#[test]
fn what_git_keeps_read_only_in_the_drafts_stays_so_or_ends_the_carve_out() {
    let root = Root::new("drafts-git");
    let copy = root.dir("work/copy");
    let drafts = root.dir("work/copy/.ovra/extensions");
    let setup = root.setup("/usr/bin");
    let ovra = copy.join(".ovra");
    // `.ovra` itself holds the drafts: that is the carve-out.
    assert!(!super::holds_drafts(&copy, std::slice::from_ref(&ovra)));
    // A hooks path or an empty submodule at the drafts or above them
    // ends it.
    for at in [drafts.clone(), copy.clone()] {
        assert!(
            super::holds_drafts(&copy, &[ovra.clone(), at.clone()]),
            "{at:?}"
        );
    }
    // One inside stays read-only on top of the writable drafts, even
    // though `.ovra` covers it in the work dir's own list.
    let sub = root.dir("work/copy/.ovra/extensions/sub");
    let hooks = root.dir("work/copy/.ovra/extensions/acme/hooks");
    let found = [ovra.clone(), sub.clone(), hooks.clone(), drafts.clone()];
    assert!(super::holds_drafts(&copy, &found));
    let inside = super::protected_inside(&setup, &drafts, &[], &found[..3]).unwrap();
    assert_eq!(inside, [hooks, sub]);
}
