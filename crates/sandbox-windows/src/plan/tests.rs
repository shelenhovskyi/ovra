#![allow(clippy::unwrap_used)]

use super::*;
use ovra_core::services::AgentState;

/// The Claude runtime's own lists, compiled here so the plans below are
/// those of `claude`'s real state. Read as source: this crate cannot depend
/// on the runtime, so the crate graph does not see this.
#[path = "../../../agent-runtime/src/claude_lists.rs"]
mod claude_lists;

/// `claude`'s state, in the account's folder `config_dir` if given.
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
        let dir = std::env::temp_dir().join(format!("ovra-win-plan-{}-{name}", std::process::id()));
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

    fn setup(&self, path: &[&str]) -> Setup {
        let path: Vec<PathBuf> = path.iter().map(|p| self.0.join(p)).collect();
        Setup {
            helper: self.file("bin/ovra"),
            home: self.dir("home"),
            path: std::env::join_paths(path).unwrap(),
            data_dir: self.dir("data"),
            caches: self.0.join("data/sandbox-caches"),
            temp: self.0.join("data/sandbox-temp"),
            protected: PROTECTED,
        }
    }

    /// The helper's line, one argument per line (a flag with its value),
    /// then the variables it sets or removes, with this root as `ROOT`.
    fn show(&self, line: &CommandLine) -> String {
        let root = self.0.display().to_string();
        let key = project_key(&self.0);
        let app = real(&self.0.join("projects").join("app")).unwrap();
        let (dir, sid) = (project_dir(&app, false), project_sid(&app, false));
        let (ro_dir, ro_sid) = (project_dir(&app, true), project_sid(&app, true));
        let clean = |s: &OsStr| {
            s.to_string_lossy()
                .replace(&sid, "SID")
                .replace(&dir, "PROJECT")
                .replace(&ro_sid, "READ-ONLY-SID")
                .replace(&ro_dir, "READ-ONLY")
                .replace(&key, "-ROOT")
                .replace(&root, "ROOT")
                .replace(':', ";")
                .replace('\\', "/")
        };
        let mut out = String::new();
        let mut args = line.args.iter();
        while let Some(arg) = args.next() {
            out.push_str(&clean(arg));
            if arg.to_string_lossy().starts_with("--") && arg != "--" && arg != HELPER_FLAG {
                out.push(' ');
                out.push_str(&clean(args.next().unwrap()));
            }
            out.push('\n');
        }
        out.push_str("environment:\n");
        for (name, value) in &line.env {
            let value = value.as_deref().map_or("(removed)".into(), clean);
            out.push_str(&format!("  {} = {value}\n", name.to_string_lossy()));
        }
        out
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn line(program: PathBuf, cwd: &Path) -> CommandLine {
    CommandLine {
        program,
        args: vec!["-p".into()],
        env: vec![("CLAUDECODE".into(), None)],
        cwd: cwd.to_path_buf(),
    }
}

fn outer_env() -> Vec<OsString> {
    [
        "Path",
        "USERPROFILE",
        "LANG",
        "GITHUB_TOKEN",
        "CLAUDE_CODE_OAUTH_TOKEN",
        "CLAUDECODE",
    ]
    .map(Into::into)
    .to_vec()
}

#[test]
fn a_direct_session_behind_a_proxy() {
    let root = Root::new("direct");
    let work = root.dir("projects/app");
    root.dir("projects/app/.git/hooks");
    root.file("projects/app/docs/CLAUDE.md");
    root.file("home/.claude.json");
    root.file("home/.claude/.credentials.json");
    root.file("home/.gitconfig");
    root.file("home/.ssh/id_ed25519");
    let claude = root.file("home/.local/bin/claude.exe");
    root.dir("home/.cargo/bin");
    root.dir("home/.ssh/bin");
    let bundle = root.file("data/net/ca.pem");
    let setup = root.setup(&["home/.cargo/bin", "home/.ssh/bin", "home", "sys/bin"]);
    root.dir("sys/bin");
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work.clone(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Proxy {
            address: "127.0.0.1:49152".into(),
            ca_bundle: Some(bundle),
            variables: vec![("GH_TOKEN".into(), "ovra-key-github".into())],
        },
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    let line = plan.line(&setup, line(claude, &work), &outer_env());
    insta::assert_snapshot!(root.show(&line));
    // Missing protected folders are made, so the agent cannot make them.
    assert!(work.join(".claude").is_dir() && work.join(".vscode").is_dir());
}

#[test]
fn a_tasks_other_repositories_are_refused_until_they_can_be_protected() {
    let root = Root::new("more-work-dirs");
    let work = root.dir("projects/app");
    let claude = root.file("home/.local/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: vec![root.dir("projects/api")],
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let err = Plan::new(&setup, &profile, &claude).unwrap_err();
    assert!(
        err.message.contains("other repositories"),
        "{}",
        err.message
    );
}

#[test]
fn a_worker_reads_its_git_folder() {
    let root = Root::new("worker");
    let main_git = root.dir("projects/app/.git");
    let work = root.dir("data/worktrees/w1");
    root.file("data/worktrees/w1/.git");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work.clone(),
        work_dir_read_only: false,
        drafts: false,
        read: vec![main_git],
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    assert!(plan.grants.contains(&(work.clone(), Right::Modify)));
    assert!(plan.denied.contains(&work.join(".git")));
    assert!(plan.grants.iter().all(|(p, _)| *p != root.0.join("data")));
}

#[test]
fn a_read_only_session_has_its_own_sid_and_writes_nothing_in_its_folder() {
    let root = Root::new("research");
    let work = root.dir("projects/app");
    root.dir("projects/app/.git");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        work_dir: work.clone(),
        work_dir_read_only: true,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        project: None,
        work_env: None,
        grants: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    // Not the SID an earlier writing session granted the folder to.
    assert_ne!(plan.sid, project_sid(&work, false));
    assert_eq!(plan.read_only, vec![work.clone()]);
    let line = plan.line(&setup, line(claude, &work), &outer_env());
    insta::assert_snapshot!(root.show(&line));
    // Nothing is made in the folder, and no package cache is granted.
    assert!(!work.join(".claude").exists());
    assert!(!root.0.join("data/sandbox-caches").exists());
}

#[test]
fn folders_holding_the_home_folder_or_ovras_data_are_refused() {
    let root = Root::new("refused");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    for work in [root.0.clone(), root.dir("home"), root.dir("home/.claude/x")] {
        let profile = SandboxProfile {
            more_work_dirs: Vec::new(),
            kind: ovra_core::services::ProfileKind::Agent,
            agent_state: claude_state(None),
            project: None,
            work_env: None,
            grants: Vec::new(),
            work_dir: work.clone(),
            work_dir_read_only: false,
            drafts: false,
            read: Vec::new(),
            write: Vec::new(),
            expose: Vec::new(),
            forward: Vec::new(),
            network: ProfileNetwork::Blocked,
        };
        assert!(
            Plan::new(&setup, &profile, &claude).is_err(),
            "{}",
            work.display()
        );
    }
}

#[cfg(unix)]
#[test]
fn a_protected_path_that_is_a_link_refuses_the_session() {
    let root = Root::new("link");
    let work = root.dir("projects/app");
    let elsewhere = root.dir("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, work.join(".claude")).unwrap();
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let error = Plan::new(&setup, &profile, &claude).unwrap_err();
    assert!(error.message.contains("is a link"), "{}", error.message);
}

#[test]
fn variable_names_match_without_case() {
    let root = Root::new("case");
    let work = root.dir("projects/app");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work.clone(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    let outer = ["Path", "userprofile", "github_token"].map(OsString::from);
    let line = plan.line(&setup, line(claude, &work), &outer);
    let removed: Vec<_> = line
        .env
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(n, _)| n.clone())
        .collect();
    assert!(removed.contains(&"github_token".into()));
    assert!(!removed.contains(&"userprofile".into()) && !removed.contains(&"Path".into()));
}

#[test]
fn each_folder_has_its_own_sid_and_keeps_it() {
    let sid = |p: &str| project_sid(Path::new(p), false);
    let a = sid("C:/work/a");
    assert_eq!(a, sid("C:/work/a"));
    assert_ne!(a, sid("C:/work/b"));
    assert_eq!(a, sid("C:/WORK/A"));
    // Read-only sessions of a folder share a SID, apart from its others.
    let read_only = project_sid(Path::new("C:/work/a"), true);
    assert_eq!(read_only, project_sid(Path::new("C:/WORK/A"), true));
    assert_ne!(read_only, a);
    assert_ne!(
        project_dir(Path::new("C:/work/a"), true),
        project_dir(Path::new("C:/work/a"), false)
    );
    // One key, three folders: each its own SID and folders.
    let names = ["C:/w/a-b", "C:/w/a b", "C:/w/a/b"].map(Path::new);
    assert_eq!(project_key(names[0]), project_key(names[1]));
    for (i, x) in names.iter().enumerate() {
        for y in &names[i + 1..] {
            assert_ne!(project_sid(x, false), project_sid(y, false));
            assert_ne!(project_dir(x, false), project_dir(y, false));
        }
    }
    assert!(
        a.starts_with("S-1-5-21-") && a.split('-').count() == 8,
        "{a}"
    );
}

#[test]
fn a_helper_installed_in_the_home_folder_can_be_started() {
    let root = Root::new("helper");
    let work = root.dir("projects/app");
    let claude = root.file("sys/bin/claude.exe");
    let mut setup = root.setup(&["sys/bin"]);
    setup.helper = root.file("home/AppData/Local/Programs/Ovra/ovra.exe");
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    let folder = root.0.join("home/AppData/Local/Programs/Ovra");
    assert!(plan.grants.contains(&(folder, Right::ReadExecute)));
}

#[test]
fn secret_folders_stay_hidden_whatever_the_case_of_their_name() {
    let root = Root::new("case-secret");
    let work = root.dir("projects/app");
    let claude = root.file("sys/bin/claude.exe");
    let tools = root.dir("home/.SSH/bin");
    let setup = root.setup(&["home/.SSH/bin", "sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    assert!(plan.grants.iter().all(|(p, _)| !p.starts_with(&tools)));
    let home_claude = root.dir("home/.Claude/x");
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: home_claude,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    assert!(Plan::new(&setup, &profile, &claude).is_err());
}

#[test]
fn server_pods_are_refused_and_forwards_left_out() {
    let root = Root::new("pods");
    let work = root.dir("projects/app");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let mut profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: vec![5173],
        network: ProfileNetwork::Blocked,
    };
    assert!(Plan::new(&setup, &profile, &claude).is_ok());
    profile.expose = vec![5173];
    let err = Plan::new(&setup, &profile, &claude).unwrap_err();
    assert!(err.to_string().contains("server pods"), "{err}");
}

#[test]
fn an_account_with_its_own_folder_is_refused() {
    let root = Root::new("account");
    let work = root.dir("projects/app");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(Some(root.dir("home/.claude-work"))),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let err = Plan::new(&setup, &profile, &claude).unwrap_err();
    assert!(err.to_string().contains("account"), "{err}");
}

#[test]
fn a_profile_without_agent_state_gets_none_of_claudes() {
    let root = Root::new("stateless");
    let work = root.dir("projects/app");
    root.file("home/.claude/.credentials.json");
    root.file("home/.claude.json");
    let claude = root.file("sys/bin/claude.exe");
    let setup = root.setup(&["sys/bin"]);
    let profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: None,
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work,
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    let home = root.0.join("home");
    let claudes = |p: &Path| p.starts_with(home.join(".claude")) || p == home.join(".claude.json");
    assert!(!plan.grants.iter().any(|(p, _)| claudes(p)), "{plan:?}");
    for name in [
        "ANTHROPIC_API_KEY",
        "CLAUDE_CODE_GIT_BASH_PATH",
        "OVRA_FAKE_CLAUDE_FIXTURE",
    ] {
        assert!(!plan.kept.contains(&name), "{name}");
    }
    assert!(plan.kept.contains(&"SystemRoot"));
}

#[test]
fn a_worker_writes_its_extension_drafts_but_no_protected_name_in_them() {
    let root = Root::new("drafts");
    let work = root.dir("projects/app");
    let note = root.file("projects/app/.ovra/extensions/acme/CLAUDE.md");
    let claude = root.file("home/.local/bin/claude.exe");
    let mut setup = root.setup(&["sys/bin"]);
    setup.protected = &[".ovra", "**/CLAUDE.md"];
    let mut profile = SandboxProfile {
        more_work_dirs: Vec::new(),
        kind: ovra_core::services::ProfileKind::Agent,
        agent_state: claude_state(None),
        project: None,
        work_env: None,
        grants: Vec::new(),
        work_dir: work.clone(),
        work_dir_read_only: false,
        drafts: false,
        read: Vec::new(),
        write: Vec::new(),
        expose: Vec::new(),
        forward: Vec::new(),
        network: ProfileNetwork::Blocked,
    };
    let drafts = work.join(".ovra").join("extensions");
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    assert!(!plan.grants.iter().any(|(p, _)| *p == drafts));
    profile.drafts = true;
    let plan = Plan::new(&setup, &profile, &claude).unwrap();
    assert!(plan.denied.contains(&work.join(".ovra")));
    assert!(plan.grants.contains(&(drafts.clone(), Right::Modify)));
    assert!(plan.denied.contains(&note), "{:?}", plan.denied);
    let mut research = profile.clone();
    research.work_dir_read_only = true;
    let plan = Plan::new(&setup, &research, &claude).unwrap();
    assert!(!plan.grants.iter().any(|(p, _)| *p == drafts));
}

#[test]
fn what_else_is_protected_in_the_drafts_stays_so_or_ends_the_carve_out() {
    let root = Root::new("drafts-held");
    let work = root.dir("projects/app");
    let drafts = root.dir("projects/app/.ovra/extensions");
    let hooks = root.dir("projects/app/.ovra/extensions/acme/hooks");
    let mut setup = root.setup(&["sys/bin"]);
    setup.protected = &[".ovra"];
    let ovra = work.join(".ovra");
    // A hooks path inside the drafts gets its own deny, though `.ovra`
    // covers it in the work dir's list.
    let (at, inside) = crate::protected::drafts(&setup, &work, &[ovra.clone(), hooks.clone()])
        .unwrap()
        .unwrap();
    assert_eq!((at, inside), (drafts.clone(), vec![hooks]));
    // One at the drafts or above them: no carve-out.
    for held in [drafts, work.clone()] {
        let found = [ovra.clone(), held.clone()];
        assert_eq!(
            crate::protected::drafts(&setup, &work, &found).unwrap(),
            None,
            "{held:?}"
        );
    }
}
