use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::Core;
use crate::fakes::{FakeSandbox, MemoryForge, MemoryGit, MemoryProjects, ScriptedAgent};
use crate::protocol::agents::{
    Account, AgentKind, AgentSettings, AgentSetup, Capabilities, ProviderInfo, SetupState,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::setup::{SandboxCheck, SetupReport, SetupResponse};
use crate::protocol::{ErrorCode, Request, Response};
use crate::runtimes::AgentRuntimes;
use crate::services::{
    AgentHost, AgentRuntime, AgentSpec, BoxFuture, ProjectStore, RunningAgent, SandboxStatus,
};

async fn check(core: &Core, params: serde_json::Value) -> Result<SetupReport, ErrorCode> {
    let request = json!({"method": "setup.check", "params": params});
    let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
    match core.handle(request).await {
        Ok(Response::Setup(SetupResponse::Report(report))) => Ok(report),
        Ok(other) => panic!("unexpected {other:?}"),
        Err(e) => Err(e.code),
    }
}

#[tokio::test]
async fn checks_every_provider_git_gh_for_origin_and_the_sandbox() {
    let projects = Arc::new(MemoryProjects::default());
    let mut settings = AgentSettings::default();
    settings
        .paths
        .insert(AgentKind::Gemini, "/opt/gemini".into());
    assert!(projects.set_agent_settings(settings).is_ok());
    let gemini = ScriptedAgent::default().as_provider(ProviderInfo {
        id: AgentKind::Gemini,
        name: "Gemini".into(),
        terminal: None,
        capabilities: Capabilities::default(),
    });
    let git = Arc::new(MemoryGit::default());
    *git.version.lock().unwrap_or_else(|e| e.into_inner()) = Some("2.47.1".into());
    let forge = Arc::new(MemoryForge::default());
    let core = Core::builder("test")
        .projects(projects)
        .agents(Arc::new(AgentRuntimes::new(vec![
            Arc::new(ScriptedAgent::default()),
            Arc::new(gemini),
        ])))
        .git(git)
        .forge(forge.clone())
        .sandbox(Arc::new(FakeSandbox::available()))
        .build();
    let root = crate::test_path!("/work/a");
    let add = json!({"method": "projects.add", "params": {"root": root}});
    let add: Request = serde_json::from_value(add).unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(add).await.is_ok());

    let report = check(&core, json!({"project": "p1"})).await;
    let report = report.unwrap_or_else(|e| panic!("{e:?}"));
    insta::assert_json_snapshot!(report);
    assert_eq!(
        *forge.asked.lock().unwrap_or_else(|e| e.into_inner()),
        [(root.into(), "origin".to_owned())]
    );
}

#[tokio::test]
async fn without_a_project_gh_is_skipped_and_missing_services_say_why() {
    let forge = Arc::new(MemoryForge::default());
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .forge(forge.clone())
        .build();

    let report = check(&core, json!({})).await;
    insta::assert_json_snapshot!(report.unwrap_or_else(|e| panic!("{e:?}")));
    assert!(
        forge
            .asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    );
    assert_eq!(
        check(&core, json!({"project": "nope"})).await.err(),
        Some(ErrorCode::NotFound)
    );
}

#[tokio::test]
async fn says_quiet_mode_applies_only_under_the_sandbox_it_trusts() {
    for (name, quiet) in [
        ("bubblewrap, Landlock, seccomp", true),
        ("Seatbelt", true),
        ("Windows sandbox user", false),
        ("fake", false),
    ] {
        let sandbox = FakeSandbox {
            status: SandboxStatus::Available {
                name: name.into(),
                gaps: Vec::new(),
            },
            ..FakeSandbox::available()
        };
        let core = Core::builder("test")
            .projects(Arc::new(MemoryProjects::default()))
            .agents(Arc::new(ScriptedAgent::default()))
            .sandbox(Arc::new(sandbox))
            .build();
        let report = check(&core, json!({})).await;
        let report = report.unwrap_or_else(|e| panic!("{e:?}"));
        let expected = SandboxCheck::Available {
            name: name.into(),
            gaps: Vec::new(),
            quiet,
        };
        assert_eq!(report.sandbox, expected, "{name}");
    }
}

/// A sandbox the person switches, off until they turn it on.
#[derive(Debug, Default)]
struct Switched {
    on: Mutex<bool>,
}

impl crate::services::Sandbox for Switched {
    fn status(&self) -> SandboxStatus {
        if *self.on.lock().unwrap_or_else(|e| e.into_inner()) {
            SandboxStatus::Available {
                name: "fake".into(),
                gaps: Vec::new(),
            }
        } else {
            SandboxStatus::Unavailable {
                reason: "off".into(),
            }
        }
    }

    fn wrap(
        &self,
        _: &crate::services::SandboxProfile,
        line: crate::services::CommandLine,
    ) -> crate::services::Result<crate::services::CommandLine> {
        Ok(line)
    }

    fn switch(&self) -> Option<bool> {
        Some(*self.on.lock().unwrap_or_else(|e| e.into_inner()))
    }

    fn set_on(&self, on: bool) -> crate::services::Result<()> {
        *self.on.lock().unwrap_or_else(|e| e.into_inner()) = on;
        Ok(())
    }
}

async fn switch(core: &Core, on: bool) -> Result<SetupReport, ErrorCode> {
    let request = json!({"method": "setup.sandbox", "params": {"on": on}});
    let request: Request = serde_json::from_value(request).unwrap_or_else(|e| panic!("{e}"));
    match core.handle(request).await {
        Ok(Response::Setup(SetupResponse::Report(report))) => Ok(report),
        Ok(other) => panic!("unexpected {other:?}"),
        Err(e) => Err(e.code),
    }
}

#[tokio::test]
async fn the_person_switches_the_sandbox_and_the_report_says_so() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .sandbox(Arc::new(Switched::default()))
        .build();
    let off = check(&core, json!({}))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(off.sandbox_switch, Some(false));
    assert!(matches!(off.sandbox, SandboxCheck::Unavailable { .. }));
    let on = switch(&core, true)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(on.sandbox_switch, Some(true));
    assert!(matches!(on.sandbox, SandboxCheck::Available { .. }));
    let off = switch(&core, false)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(off.sandbox_switch, Some(false));
}

#[tokio::test]
async fn a_sandbox_without_a_switch_is_never_turned_off() {
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .sandbox(Arc::new(FakeSandbox::available()))
        .build();
    let report = check(&core, json!({}))
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    assert_eq!(report.sandbox_switch, None);
    assert_eq!(
        switch(&core, false).await.err(),
        Some(ErrorCode::Unavailable)
    );
    let none = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::default()))
        .build();
    assert_eq!(
        switch(&none, true).await.err(),
        Some(ErrorCode::Unavailable)
    );
}

/// Claude whose accounts are signed in only in `signed_in` (`None`: the
/// default account), remembering which folders were checked.
#[derive(Debug, Default)]
struct Accounts {
    inner: ScriptedAgent,
    signed_in: Vec<Option<PathBuf>>,
    /// Every account finds no `claude`.
    missing: bool,
    /// Signed out only in the sandbox (`docs/specs/sandbox-sign-in.md`).
    in_sandbox: bool,
    checked: Mutex<Vec<Option<PathBuf>>>,
}

impl AgentRuntime for Accounts {
    fn providers(&self) -> Vec<ProviderInfo> {
        self.inner.providers()
    }
    fn start(
        &self,
        spec: AgentSpec,
        host: AgentHost,
    ) -> crate::services::Result<Box<dyn RunningAgent>> {
        self.inner.start(spec, host)
    }
    fn setup(
        &self,
        _: AgentKind,
        _: Option<PathBuf>,
        config_dir: Option<PathBuf>,
    ) -> BoxFuture<'_, AgentSetup> {
        let state = if self.missing {
            SetupState::NotFound
        } else if self.signed_in.contains(&config_dir) {
            SetupState::Ready
        } else if self.in_sandbox {
            SetupState::SignedOutInSandbox
        } else {
            SetupState::SignedOut
        };
        self.checked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(config_dir);
        Box::pin(async move {
            AgentSetup {
                path: None,
                executable: None,
                version: None,
                state,
                billing: None,
                api_key_in_env: false,
                install: None,
            }
        })
    }
}

fn work_account() -> AgentSettings {
    AgentSettings {
        accounts: vec![Account {
            provider: AgentKind::Claude,
            id: "account-1".into(),
            name: "Work".into(),
            config_dir: Some("/home/me/.claude-work".into()),
        }],
        ..AgentSettings::default()
    }
}

async fn claude_state(core: &Core, params: serde_json::Value) -> SetupState {
    let report = check(core, params)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"));
    let claude = report
        .agents
        .into_iter()
        .find(|a| a.id == AgentKind::Claude);
    claude
        .unwrap_or_else(|| panic!("no Claude row"))
        .setup
        .state
}

#[tokio::test]
async fn claude_is_judged_by_the_account_tasks_use_not_every_account() {
    let work = Some(PathBuf::from("/home/me/.claude-work"));
    // The work account is signed in, the default one is not.
    let projects = Arc::new(MemoryProjects::default());
    assert!(projects.set_agent_settings(work_account()).is_ok());
    let agents = Arc::new(Accounts {
        signed_in: vec![work.clone()],
        ..Accounts::default()
    });
    let core = Core::builder("test")
        .projects(projects.clone())
        .agents(agents.clone())
        .build();
    let add = json!({"method": "projects.add", "params": {"root": crate::test_path!("/work/a")}});
    let add: Request = serde_json::from_value(add).unwrap_or_else(|e| panic!("{e}"));
    assert!(core.handle(add).await.is_ok());

    // Without a project, one signed-in account is enough.
    assert_eq!(claude_state(&core, json!({})).await, SetupState::Ready);
    // A project that uses the default account needs that one...
    assert_eq!(
        claude_state(&core, json!({"project": "p1"})).await,
        SetupState::SignedOut
    );
    // ...and one that uses the work account does not mind the default one.
    let mut settings = work_account();
    settings
        .project_accounts
        .insert(ProjectId("p1".into()), "account-1".into());
    assert!(projects.set_agent_settings(settings).is_ok());
    agents
        .checked
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
    assert_eq!(
        claude_state(&core, json!({"project": "p1"})).await,
        SetupState::Ready
    );
    assert_eq!(
        *agents.checked.lock().unwrap_or_else(|e| e.into_inner()),
        [work]
    );
}

#[tokio::test]
async fn without_a_project_and_no_account_signed_in_the_default_one_says_why() {
    let projects = Arc::new(MemoryProjects::default());
    assert!(projects.set_agent_settings(work_account()).is_ok());
    let agents = Arc::new(Accounts::default());
    let core = Core::builder("test")
        .projects(projects)
        .agents(agents.clone())
        .build();
    assert_eq!(claude_state(&core, json!({})).await, SetupState::SignedOut);
    assert_eq!(
        *agents.checked.lock().unwrap_or_else(|e| e.into_inner()),
        [None, Some(PathBuf::from("/home/me/.claude-work"))]
    );
}

#[tokio::test]
async fn a_missing_claude_is_checked_once_not_per_account() {
    let projects = Arc::new(MemoryProjects::default());
    assert!(projects.set_agent_settings(work_account()).is_ok());
    let agents = Arc::new(Accounts {
        missing: true,
        ..Accounts::default()
    });
    let core = Core::builder("test")
        .projects(projects)
        .agents(agents.clone())
        .build();
    assert_eq!(claude_state(&core, json!({})).await, SetupState::NotFound);
    assert_eq!(
        *agents.checked.lock().unwrap_or_else(|e| e.into_inner()),
        [None]
    );
}

#[tokio::test]
async fn an_account_signed_out_in_the_sandbox_moves_on_like_a_signed_out_one() {
    let projects = Arc::new(MemoryProjects::default());
    assert!(projects.set_agent_settings(work_account()).is_ok());
    let work = Some(PathBuf::from("/home/me/.claude-work"));
    let signed_in = Arc::new(Accounts {
        signed_in: vec![work],
        in_sandbox: true,
        ..Accounts::default()
    });
    let core = Core::builder("test")
        .projects(projects.clone())
        .agents(signed_in)
        .build();
    assert_eq!(claude_state(&core, json!({})).await, SetupState::Ready);
    // None ready: the default account's state says why.
    let none = Arc::new(Accounts {
        in_sandbox: true,
        ..Accounts::default()
    });
    let core = Core::builder("test")
        .projects(projects)
        .agents(none)
        .build();
    assert_eq!(
        claude_state(&core, json!({})).await,
        SetupState::SignedOutInSandbox
    );
}
