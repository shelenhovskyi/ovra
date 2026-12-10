#![allow(clippy::unwrap_used)]

use std::ffi::OsStr;

use ovra_services::{AgentState, WorkEnv};

use super::*;

/// The Claude runtime's own lists, compiled here so the plans below are
/// those of `claude`'s real state. Read as source: this crate cannot depend
/// on the runtime, so the crate graph does not see this.
#[path = "../../../agent-runtime/src/claude_lists.rs"]
mod claude_lists;

fn claude_state(config_dir: Option<PathBuf>) -> Option<AgentState> {
    Some(AgentState {
        lists: &claude_lists::CLAUDE_LISTS,
        config_dir,
    })
}

const PROTECTED: &[&str] = &[".claude", ".vscode", "**/CLAUDE.md"];

struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        // Under `/var/tmp`, which sorts the same against the system paths the
        // profile lists on every OS (on macOS it is `/private/var/tmp`).
        let dir =
            Path::new("/var/tmp").join(format!("ovra-mac-plan-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(real(&dir).unwrap())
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

    fn setup(&self) -> Setup {
        let path = ["home/.cargo/bin", "home/.docker/bin", "usr/bin", "home"].map(|p| self.dir(p));
        Setup {
            helper: self.file("bin/ovra"),
            home: self.dir("home"),
            path: std::env::join_paths(path).unwrap(),
            toolchains: vec![self.dir("home/.rustup")],
            data_dir: self.dir("data"),
            caches: self.0.join("data/sandbox-caches"),
            temp: self.0.join("data/sandbox-temp"),
            hidden: vec![self.dir("tmp")],
            protected: PROTECTED,
        }
    }

    fn line(&self) -> CommandLine {
        CommandLine {
            program: self.file("home/.local/share/claude/versions/2.0"),
            args: vec!["-p".into()],
            env: vec![("CLAUDECODE".into(), None)],
            cwd: self.dir("projects/app"),
        }
    }

    fn profile(&self) -> SandboxProfile {
        SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ProfileKind::Agent,
            agent_state: claude_state(None),
            project: Some(ProjectId("p1".into())),
            work_env: None,
            grants: Vec::new(),
            work_dir: self.dir("projects/app"),
            work_dir_read_only: false,
            drafts: false,
            read: vec![self.dir("projects/main.git")],
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ProfileNetwork::Blocked,
        }
    }

    fn clean(&self, text: &str) -> String {
        let key = project_key(&self.0);
        let folded = crate::sbpl::fold_for_tests(&self.0.display().to_string());
        let temp = cache_key(None, &self.0.join("projects/app"));
        let folded_key = crate::sbpl::fold_for_tests(&key);
        text.replace(&temp, "WORK-DIR-KEY")
            .replace(&folded, "ROOT")
            .replace(&folded_key, "-ROOT")
            .replace(&key, "-ROOT")
            .replace(&self.0.display().to_string(), "ROOT")
    }

    /// The helper's line without the profile, one flag and its value per
    /// line, then the variables it sets or removes.
    fn show(&self, line: &CommandLine) -> String {
        let clean = |s: &OsStr| self.clean(&s.to_string_lossy());
        let mut out = String::new();
        let mut args = line.args.iter();
        while let Some(arg) = args.next() {
            if arg == "--profile" {
                args.next();
                out.push_str("--profile <profile>\n");
                continue;
            }
            out.push_str(&clean(arg));
            if arg == "--env" || arg == "--bridge" {
                out.push(' ');
                out.push_str(&clean(args.next().unwrap()));
            }
            out.push('\n');
        }
        out.push_str("env:\n");
        for (name, value) in &line.env {
            match value {
                Some(value) => out.push_str(&format!("  {}={}\n", clean(name), clean(value))),
                None => out.push_str(&format!("  -{}\n", clean(name))),
            }
        }
        out.push_str(&format!("cwd: {}\n", clean(line.cwd.as_os_str())));
        out
    }

    fn profile_text(&self, plan: &Plan) -> String {
        self.clean(&crate::sbpl::profile(plan).unwrap())
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn outer() -> Vec<OsString> {
    [
        "HOME",
        "GITHUB_TOKEN",
        "SSH_AUTH_SOCK",
        "ANTHROPIC_API_KEY",
        "NO_PROXY",
        "CLAUDE_CODE_OAUTH_TOKEN",
    ]
    .map(OsString::from)
    .to_vec()
}

#[test]
fn an_agent_session() {
    let root = Root::new("agent");
    root.file("home/.gitconfig");
    root.file("home/.cargo/credentials.toml");
    let setup = root.setup();
    let mut profile = root.profile();
    let bundle = root.file("tmp/ca.pem");
    let socket = root.file("tmp/net/p.sock");
    profile.network = ProfileNetwork::Proxy {
        address: socket.display().to_string(),
        ca_bundle: Some(bundle),
        variables: vec![("GH_TOKEN".into(), "ovra-key-github".into())],
    };
    profile.work_env = Some(WorkEnv {
        port: 41000,
        worktree_root: root.dir("projects/app"),
        main_root: root.dir("projects/main"),
    });
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    insta::assert_snapshot!("agent_profile", root.profile_text(&plan));
    let line = plan.line(&setup, root.line(), &outer()).unwrap();
    insta::assert_snapshot!("agent_line", root.show(&line));
}

#[test]
fn a_tasks_other_repositories_are_refused_until_they_can_be_protected() {
    let root = Root::new("more-work-dirs");
    let setup = root.setup();
    let mut profile = root.profile();
    profile.more_work_dirs.push(root.dir("projects/api"));
    let err = Plan::agent(&setup, &profile, &root.line()).unwrap_err();
    assert!(
        err.message.contains("other repositories"),
        "{}",
        err.message
    );
}

#[test]
fn a_research_session_writes_nothing_in_its_folder() {
    let root = Root::new("research");
    let setup = root.setup();
    let mut profile = root.profile();
    profile.work_dir_read_only = true;
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    let work = root.dir("projects/app");
    assert!(plan.read.contains(&work));
    assert!(!plan.write.iter().any(|w| w.starts_with(&work)));
}

#[test]
fn an_open_network_reaches_any_address_but_no_unix_socket_outside_the_temp_folder() {
    let root = Root::new("open");
    let setup = root.setup();
    let mut profile = root.profile();
    profile.network = ProfileNetwork::Open;
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    let text = root.profile_text(&plan);
    assert!(
        text.contains("(allow network-outbound (remote ip \"*:*\"))"),
        "{text}"
    );
    assert!(!text.contains("network*"), "{text}");
    let unix: Vec<_> = text.lines().filter(|l| l.contains("unix-socket")).collect();
    assert!(unix.iter().all(|l| l.contains("(subpath ")), "{unix:?}");
}

#[test]
fn a_protected_name_that_is_a_link_keeps_its_target_read_only() {
    let root = Root::new("link");
    let setup = root.setup();
    let target = root.dir("projects/app/notes");
    std::os::unix::fs::symlink(&target, root.0.join("projects/app/.claude")).unwrap();
    let plan = Plan::agent(&setup, &root.profile(), &root.line()).unwrap();
    assert!(
        plan.protected.contains(&Pattern::Under(target)),
        "{:?}",
        plan.protected
    );
}

#[test]
fn an_accounts_own_folder_replaces_the_default_one() {
    let root = Root::new("account");
    let setup = root.setup();
    let work = root.dir("home/.claude-work");
    let mut profile = root.profile();
    profile.agent_state = claude_state(Some(work.clone()));
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert!(plan.read.contains(&work));
    assert!(!plan.read.iter().any(|r| r.ends_with(".claude")));
    assert!(
        plan.set
            .contains(&("CLAUDE_CONFIG_DIR".into(), Some(work.into())))
    );
    // Any other folder is refused.
    profile.agent_state = claude_state(Some(root.dir("home/elsewhere")));
    assert!(Plan::agent(&setup, &profile, &root.line()).is_err());
}

#[test]
fn what_no_session_gets() {
    let root = Root::new("refused");
    let setup = root.setup();
    let line = root.line();
    let refused = |change: &dyn Fn(&mut SandboxProfile)| {
        let mut profile = root.profile();
        change(&mut profile);
        Plan::agent(&setup, &profile, &line)
            .and_then(|plan| plan.line(&setup, line.clone(), &[]))
            .err()
            .map(|e| e.message)
    };
    let pod = refused(&|p| {
        p.kind = ProfileKind::Pod;
        p.expose = vec![3000];
    });
    assert!(pod.unwrap().contains("server pods"));
    assert!(refused(&|p| p.kind = ProfileKind::Browser).is_some());
    assert!(refused(&|p| p.work_dir = root.dir("home")).is_some());
    assert!(refused(&|p| p.read = vec![root.0.clone()]).is_some());
    assert!(refused(&|p| p.write = vec![root.dir("home/.claude/agents")]).is_some());
    assert!(refused(&|p| p.write = vec![root.dir("home/.Claude-x")]).is_some());
    assert!(refused(&|p| p.work_dir = root.dir("projects/a\"b")).is_some());
}

#[test]
fn a_language_server() {
    let root = Root::new("server");
    let setup = root.setup();
    let profile = ServerProfile {
        project: root.dir("projects/app"),
        cache_dir: root.dir("data/lsp/p1/rust"),
        read: Vec::new(),
        hide: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let mut line = root.line();
    line.env = vec![(
        "CARGO_TARGET_DIR".into(),
        Some(root.dir("data/lsp/p1/rust/target").into()),
    )];
    let plan = Plan::server(&setup, &profile, &line).unwrap();
    assert!(!plan.developer_tools);
    assert_eq!(plan.write, vec![root.dir("data/lsp/p1/rust")]);
    assert!(plan.read.contains(&root.dir("projects/app")));
    assert_eq!(plan.net, Net::Blocked);
    assert_eq!(plan.sockets, None);
    let text = root.profile_text(&plan);
    assert!(!text.contains("launchservices") && !text.contains("windowserver"));
    assert!(
        plan.never
            .iter()
            .all(|n| !matches!(n, Pattern::Under(p) if p.ends_with(".claude")))
    );
    let shown = root.show(&plan.line(&setup, line.clone(), &outer()).unwrap());
    assert!(
        shown.contains("CARGO_TARGET_DIR=ROOT/data/lsp/p1/rust/target"),
        "{shown}"
    );
    assert!(!shown.contains("--env ANTHROPIC_API_KEY"), "{shown}");
    // The project's secrets are never read, also where a link leads.
    let key = root.file("projects/app/keys/real.pem");
    std::os::unix::fs::symlink(&key, root.0.join("projects/app/linked.pem")).unwrap();
    let mut hiding = profile.clone();
    let env = root.0.join("projects/app/.env");
    hiding.hide = vec![env.clone(), root.0.join("projects/app/linked.pem")];
    let plan = Plan::server(&setup, &hiding, &line).unwrap();
    for hidden in [
        env,
        root.0.join("projects/app/linked.pem"),
        real(&key).unwrap(),
    ] {
        assert!(
            plan.never.contains(&Pattern::Under(hidden.clone())),
            "{hidden:?}"
        );
    }
    let mut outside = profile.clone();
    outside.cache_dir = root.dir("data/elsewhere");
    assert!(Plan::server(&setup, &outside, &line).is_err());
    let mut networked = profile;
    networked.network = ProfileNetwork::Open;
    assert!(Plan::server(&setup, &networked, &line).is_err());
}

#[test]
fn only_claudes_missing_login_file_becomes_writable() {
    let root = Root::new("login");
    let setup = root.setup();
    let config = root.dir("home/.claude");
    let plan = Plan::agent(&setup, &root.profile(), &root.line()).unwrap();
    assert!(plan.write_files.contains(&config.join(".credentials.json")));
    assert_eq!(plan.write_siblings, [config.join(".credentials.json")]);
    assert_eq!(
        plan.write_dirs,
        [
            config.join(".oauth_refresh.lock"),
            config.join(".storage-write.lock")
        ]
    );
    // A link (or a folder) in its place is never given.
    std::os::unix::fs::symlink(root.dir("elsewhere"), config.join(".credentials.json")).unwrap();
    let plan = Plan::agent(&setup, &root.profile(), &root.line()).unwrap();
    assert!(
        !plan
            .write_files
            .iter()
            .any(|f| f.ends_with(".credentials.json"))
    );
    assert!(plan.write_siblings.is_empty() && plan.write_dirs.is_empty());
    // The same in an account's own folder.
    let work = root.dir("home/.claude-work");
    let mut profile = root.profile();
    profile.agent_state = claude_state(Some(work.clone()));
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert!(plan.write_files.contains(&work.join(".credentials.json")));
    assert_eq!(
        plan.write_dirs,
        [
            work.join(".oauth_refresh.lock"),
            work.join(".storage-write.lock")
        ]
    );
    // Another provider's missing login file stays out.
    static OTHER: ProviderLists = ProviderLists {
        name: "Other",
        home_dir: ".claude",
        state_file: ".claude.json",
        config_var: "OTHER_HOME",
        private: &[],
        in_place: &[],
        files: &["auth.json"],
        files_made: &[],
        projects: "projects",
        project_memory: "memory",
        env: &[],
        windows_env: &[],
        fixture_var: "OTHER_FIXTURE",
        layered: false,
    };
    profile.agent_state = Some(AgentState {
        lists: &OTHER,
        config_dir: None,
    });
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert!(!plan.write_files.iter().any(|f| f.ends_with("auth.json")));
    assert!(plan.write_siblings.is_empty() && plan.write_dirs.is_empty());
    // Nor a sibling for a writable file that is not a login.
    fs::write(config.join("auth.json"), "").unwrap();
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert!(plan.write_files.iter().any(|f| f.ends_with("auth.json")));
    assert!(plan.write_siblings.is_empty() && plan.write_dirs.is_empty());
}

#[test]
fn a_sign_in_adds_only_a_loopback_listener() {
    let root = Root::new("sign-in");
    let setup = root.setup();
    let config = root.dir("home/.claude-work");
    let socket = root.file("tmp/net/s.sock");
    let network = ProfileNetwork::Proxy {
        address: socket.display().to_string(),
        ca_bundle: None,
        variables: Vec::new(),
    };
    let work_dir = root.dir("data/sign-in");
    let mut line = root.line();
    line.args = vec!["auth".into(), "login".into()];
    line.cwd = work_dir.clone();
    let state = claude_state(Some(config.clone())).unwrap();
    let plan = Plan::sign_in(
        &setup,
        state.clone(),
        network.clone(),
        &line,
        work_dir.clone(),
    )
    .unwrap();
    let key = cache_key(None, &work_dir);
    insta::assert_snapshot!(
        "sign_in_profile",
        root.profile_text(&plan).replace(&key, "SIGN-IN-KEY")
    );
    // What it writes: its empty folder, the login file with its sibling and
    // locks, and nothing of the person's projects.
    assert!(plan.write.contains(&work_dir));
    assert!(plan.write_files.contains(&config.join(".credentials.json")));
    assert_eq!(
        plan.write_dirs,
        [
            config.join(".oauth_refresh.lock"),
            config.join(".storage-write.lock")
        ]
    );
    assert!(
        !plan
            .write
            .iter()
            .any(|w| w.starts_with(root.0.join("projects")))
    );
    let caches = real(&setup.caches).unwrap();
    assert!(!plan.write.iter().any(|w| w.starts_with(&caches)));
    assert!(!plan.set.iter().any(|(name, _)| name == "npm_config_cache"));
    // The same plan as an agent session's, but for the sign-in's own rules
    // and the package caches.
    let mut session = plan.clone();
    session.sign_in = false;
    let profile = SandboxProfile {
        work_dir: work_dir.clone(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        more_work_dirs: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network,
        kind: ProfileKind::Agent,
        agent_state: Some(state),
        project: None,
        work_env: None,
        grants: Vec::new(),
    };
    // Nor Xcode's tools.
    assert!(!plan.developer_tools);
    let mut agent = Plan::agent_with(&setup, &profile, &line, false).unwrap();
    agent.write.retain(|dir| !dir.starts_with(&caches));
    agent
        .set
        .retain(|(name, _)| !CACHES.iter().any(|(var, _)| name == var));
    assert_eq!(session, agent);
    let with = root.profile_text(&plan);
    let without = root.profile_text(&session);
    assert!(with.contains(crate::sbpl::SIGN_IN));
    // Not even the sign-in opens a program: Ovra opens its page.
    assert!(!with.contains("lsopen") && !with.contains("launchservices"));
    assert_eq!(with.replacen(crate::sbpl::SIGN_IN, "", 1), without);
}

#[test]
fn only_an_agent_session_gets_xcode_and_never_the_persons_builds() {
    let root = Root::new("xcode");
    let setup = root.setup();
    let plan = Plan::agent(&setup, &root.profile(), &root.line()).unwrap();
    assert!(plan.developer_tools);
    assert!(root.profile_text(&plan).contains("CoreSimulatorService"));
    let home = real(&setup.home).unwrap();
    // Not the builds, packages and modules the person's own tools trust.
    for name in [
        "Library/Developer",
        ".swiftpm",
        "Library/org.swift.swiftpm",
        "Library/Caches",
    ] {
        assert!(
            !plan
                .write
                .iter()
                .any(|dir| dir.starts_with(home.join(name))),
            "{name}"
        );
    }
    let modules = plan
        .set
        .iter()
        .find(|(name, _)| name == "CLANG_MODULE_CACHE_PATH")
        .and_then(|(_, value)| value.clone())
        .unwrap();
    assert!(Path::new(&modules).starts_with(real(&setup.caches).unwrap()));
}

#[test]
fn no_agent_session_listens_on_loopback_or_opens_anything() {
    let root = Root::new("no-sign-in");
    let setup = root.setup();
    for network in [ProfileNetwork::Blocked, ProfileNetwork::Open] {
        let mut profile = root.profile();
        profile.network = network;
        let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
        let text = root.profile_text(&plan);
        assert!(!text.contains("(local ip"), "{text}");
        assert!(!text.contains("lsopen") && !text.contains("launchservices"));
    }
}

impl Root {
    fn browser(&self) -> (SandboxProfile, CommandLine) {
        let work_dir = self.dir("tmp/ovra-browser-1");
        let program = self.file("home/Applications/Google Chrome.app/Contents/MacOS/Google Chrome");
        let profile = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ProfileKind::Browser,
            agent_state: None,
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: work_dir.clone(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ProfileNetwork::Proxy {
                address: self
                    .file("tmp/proxy.sock")
                    .into_os_string()
                    .into_string()
                    .unwrap(),
                ca_bundle: None,
                variables: Vec::new(),
            },
        };
        let line = CommandLine {
            program,
            args: Plan::browser_args(vec![
                "--headless=new".into(),
                format!("--proxy-server={BROWSER_PROXY}").into(),
                "--proxy-server=http://elsewhere:1".into(),
            ]),
            env: vec![("OVRA_PROXY_TOKEN".into(), Some("0".repeat(32).into()))],
            cwd: work_dir,
        };
        (profile, line)
    }
}

#[test]
fn the_browser_writes_only_its_profile_and_reaches_only_the_bridge() {
    let root = Root::new("browser");
    let setup = root.setup();
    let (profile, line) = root.browser();
    assert_eq!(
        line.args[1],
        OsString::from(crate::sbpl::browser_proxy_arg())
    );
    assert_eq!(
        line.args[2],
        OsString::from("--proxy-server=http://elsewhere:1")
    );
    let plan = Plan::browser(&setup, &profile, &line).unwrap();
    assert!(!plan.developer_tools);
    let work_dir = real(&profile.work_dir).unwrap();
    assert_eq!(plan.write, vec![work_dir.clone()]);
    assert!(plan.write_files.is_empty() && plan.protected.is_empty());
    // The app in the hidden home folder is readable, nothing else there.
    assert_eq!(
        plan.read,
        vec![root.0.join("home/Applications/Google Chrome.app")]
    );
    assert!(plan.hidden.contains(&setup.home));
    assert_eq!(plan.browser.as_deref(), Some("com.google.Chrome"));
    assert!(!plan.sign_in);
    assert!(matches!(plan.net, Net::Bridge(_)));
    assert!(plan.set.contains(&("HOME".into(), Some(work_dir.into()))));
    let text = root.profile_text(&plan);
    let chrome = crate::sbpl::chrome("com.google.Chrome").unwrap();
    assert!(text.contains(&chrome), "{text}");
    assert!(text.contains(r#"#"^com[.]google[.]Chrome[.]MachPortRendezvousServer[.][0-9]+$""#));
    assert!(text.contains(&format!("localhost:{}", crate::sbpl::PORT_MARK)));
    // Launch Services, which can open programs: the owner accepted it for
    // the browser alone (2026-12-04).
    assert!(text.contains("com.apple.coreservices.launchservicesd"));
    // Nothing by prefix, no shared memory, no preferences but its own and
    // the global ones.
    for never in [
        "global-name-prefix",
        "ipc-posix-shm-write",
        "iokit-get-properties",
        "(allow user-preference-read)\n",
    ] {
        assert!(!text.contains(never), "{never}");
    }
    assert!(crate::sbpl::chrome("com.evil\")]").is_err());
    let agent = Plan::agent(&setup, &root.profile(), &root.line()).unwrap();
    assert!(!root.profile_text(&agent).contains("mach-register"));
    insta::assert_snapshot!(root.show(&plan.line(&setup, line, &[]).unwrap()));
}

#[test]
fn the_browser_gets_nothing_but_its_profile_folder() {
    let root = Root::new("browser-more");
    let setup = root.setup();
    let (profile, line) = root.browser();
    let refused = |profile: SandboxProfile| Plan::browser(&setup, &profile, &line).is_err();
    assert!(refused(SandboxProfile {
        write: vec![root.dir("projects/app")],
        ..profile.clone()
    }));
    assert!(refused(SandboxProfile {
        read: vec![root.dir("projects/app")],
        ..profile.clone()
    }));
    assert!(refused(SandboxProfile {
        agent_state: claude_state(None),
        ..profile.clone()
    }));
    assert!(refused(SandboxProfile {
        network: ProfileNetwork::Open,
        ..profile.clone()
    }));
    // Only a fresh folder of its own, never in the home folder or
    // Ovra's data.
    for dir in [
        "tmp/profile",
        "tmp/ovra-browser-",
        "home/ovra-browser-2",
        "data/ovra-browser-2",
    ] {
        assert!(
            refused(SandboxProfile {
                work_dir: root.dir(dir),
                ..profile.clone()
            }),
            "{dir}"
        );
    }
    // Only Chrome or Chromium, whose processes' names it knows.
    let other = CommandLine {
        program: root.file("Applications/Other.app/Contents/MacOS/Other"),
        ..line.clone()
    };
    assert!(Plan::browser(&setup, &profile, &other).is_err());
    assert!(refused(SandboxProfile {
        kind: ProfileKind::Agent,
        ..profile.clone()
    }));
    assert!(Plan::browser(&setup, &profile, &line).is_ok());
}

#[test]
fn the_browser_profile_drops_the_agents_preference_rule() {
    assert!(crate::sbpl::base_for_tests().contains("(allow user-preference-read)\n"));
}

fn grant(path: &Path, write: bool) -> ovra_services::protocol::agents::BoundaryGrant {
    ovra_services::protocol::agents::BoundaryGrant {
        path: path.display().to_string(),
        write,
    }
}

#[test]
fn a_written_grant_keeps_git_copies_keys_and_startup_files_out() {
    let root = Root::new("grant");
    let setup = root.setup();
    let code = root.dir("home/out");
    let read = root.dir("home/.config");
    root.file("home/dotfiles/zshrc");
    std::os::unix::fs::symlink(
        root.0.join("home/dotfiles/zshrc"),
        root.0.join("home/.zshrc"),
    )
    .unwrap();
    let mut profile = root.profile();
    profile.grants = vec![grant(&code, true), grant(&read, false)];
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert!(plan.write.contains(&code));
    assert!(plan.read.contains(&read));
    for name in [".git", ".ovra-copies", ".claude"] {
        let named = Pattern::Named {
            root: code.clone(),
            name: name.into(),
        };
        assert!(plan.protected.contains(&named), "{name}");
    }
    let home = real(&setup.home).unwrap();
    assert!(
        plan.never
            .contains(&Pattern::Under(home.join(".config/gh")))
    );
    assert!(
        plan.protected
            .contains(&Pattern::Under(home.join(".zshrc")))
    );
    // Without grants, the profile is as before.
    let plain = Plan::agent(&setup, &root.profile(), &root.line()).unwrap();
    assert!(
        !plain
            .protected
            .contains(&Pattern::Under(home.join(".zshrc")))
    );
}

#[test]
fn a_grant_of_the_home_folder_ovras_data_or_agent_state_is_refused() {
    let root = Root::new("grant-refused");
    let setup = root.setup();
    let caches = root.dir("data/sandbox-caches");
    let state = root.dir("home/.claude-work");
    std::os::unix::fs::symlink(&state, root.0.join("home/work")).unwrap();
    root.dir("home/code/app/.git/hooks");
    for (path, write) in [
        (root.0.join("home"), false),
        (caches, false),
        (root.0.join("data"), false),
        // An agent's login, read, by name or through a link.
        (state.clone(), false),
        (root.0.join("home/work"), false),
        // A repository's hooks would run as the person.
        (root.0.join("home/code"), true),
        (root.0.join("home/code/app"), true),
        (root.dir("home/code/app/src"), true),
    ] {
        let mut profile = root.profile();
        profile.grants = vec![grant(&path, write)];
        assert!(
            Plan::agent(&setup, &profile, &root.line()).is_err(),
            "{}",
            path.display()
        );
    }
}

#[test]
fn a_worker_writes_its_extension_drafts_but_no_protected_name_in_them() {
    let root = Root::new("drafts");
    let mut setup = root.setup();
    setup.protected = &[".ovra", "**/CLAUDE.md"];
    let mut profile = root.profile();
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert_eq!(plan.drafts, None);
    assert!(!root.profile_text(&plan).contains("extensions"));
    profile.drafts = true;
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    let drafts = root.dir("projects/app").join(".ovra/extensions");
    assert_eq!(plan.drafts.as_ref(), Some(&drafts));
    let text = root.profile_text(&plan);
    let rule = text
        .split("(allow file-write*")
        .find(|r| r.contains(".ovra/extensions"))
        .unwrap_or_else(|| panic!("{text}"));
    // Its own rule: `.ovra` above it does not keep it out, CLAUDE.md and
    // `.git` in it do.
    assert!(rule.contains("(require-not"), "{rule}");
    assert!(
        rule.contains("[cC][lL][aA][uU][dD][eE][.][mM][dD]"),
        "{rule}"
    );
    assert!(rule.contains("[.][gG][iI][tT]"), "{rule}");
    assert!(!rule.contains("[.][oO][vV][rR][aA](/.*)?$"), "{rule}");
    assert!(drafts.is_dir());
    // A link in its place is never followed.
    fs::remove_dir(&drafts).unwrap();
    std::os::unix::fs::symlink(root.dir("elsewhere"), &drafts).unwrap();
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert_eq!(plan.drafts, None);
    // The main rule still keeps `.ovra` out.
    let text = root.profile_text(&plan);
    assert!(text.contains("[.][oO][vV][rR][aA](/.*)?$"), "{text}");
    let mut research = profile.clone();
    research.work_dir_read_only = true;
    let plan = Plan::agent(&setup, &research, &root.line()).unwrap();
    assert_eq!(plan.drafts, None);
}

#[test]
fn what_else_is_protected_in_the_drafts_stays_so_or_ends_the_carve_out() {
    let root = Root::new("drafts-held");
    let mut setup = root.setup();
    setup.protected = &[".ovra", ".claude"];
    let mut profile = root.profile();
    profile.drafts = true;
    let app = root.dir("projects/app");
    // A protected name linked into the drafts: its target stays out of
    // the drafts' rule.
    let acme = root.dir("projects/app/.ovra/extensions/acme");
    std::os::unix::fs::symlink(&acme, app.join(".claude")).unwrap();
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert!(plan.drafts.is_some());
    let text = root.profile_text(&plan);
    let drafts = "(subpath \"ROOT/projects/app/.ovra/extensions\")";
    let rule = text
        .split("(allow file-write*")
        .find(|r| r.contains(drafts))
        .unwrap_or_else(|| panic!("{text}"));
    assert!(rule.contains("/[aA][cC][mM][eE](/.*)?$"), "{rule}");
    // Linked to the drafts themselves: no carve-out at all.
    fs::remove_file(app.join(".claude")).unwrap();
    std::os::unix::fs::symlink(app.join(".ovra/extensions"), app.join(".claude")).unwrap();
    let plan = Plan::agent(&setup, &profile, &root.line()).unwrap();
    assert_eq!(plan.drafts, None);
}
