//! The setup check (`setup.check`): asks every service what it needs from
//! this computer, all at once, and reports the facts. Nothing here starts
//! an agent; the one change is the person's sandbox switch
//! (`setup.sandbox`).

use std::path::PathBuf;
use std::sync::Arc;

use crate::Core;
use crate::agents::accounts;
use crate::protocol::agents::{AgentKind, AgentSettings, AgentSetup, SetupState};
use crate::protocol::projects::ProjectId;
use crate::protocol::setup::{
    AgentCheck, GitTool, Probe, SandboxCheck, SetupReport, SetupRequest, SetupResponse,
};
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::{AgentRuntime, Forge, GitService, ProjectStore, Sandbox, SandboxStatus};

/// The services a check asks, apart from the core so each check can run
/// on its own task.
#[derive(Debug)]
pub(crate) struct Services {
    pub(crate) agents: Arc<dyn AgentRuntime>,
    pub(crate) projects: Arc<dyn ProjectStore>,
    pub(crate) git: Arc<dyn GitService>,
    pub(crate) forge: Arc<dyn Forge>,
    pub(crate) sandbox: Option<Arc<dyn Sandbox>>,
}

pub(crate) async fn handle(core: &Core, request: SetupRequest) -> Result<Response, ProtocolError> {
    let project = match request {
        SetupRequest::Check { project } => project,
        SetupRequest::Sandbox { on } => {
            let sandbox = core.setup_services().sandbox.ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "this build of Ovra has no sandbox")
            })?;
            sandbox.set_on(on)?;
            None
        }
    };
    let root = project.as_ref().map(|id| core.root(id)).transpose()?;
    let report = check(core.setup_services(), project, root).await;
    Ok(Response::Setup(SetupResponse::Report(report)))
}

async fn check(
    services: Services,
    project: Option<ProjectId>,
    root: Option<PathBuf>,
) -> SetupReport {
    // Unreadable settings check every agent where it is searched for.
    let settings = services.projects.agent_settings().unwrap_or_default();
    let agents: Vec<_> = services
        .agents
        .providers()
        .into_iter()
        .map(|provider| {
            let runtime = services.agents.clone();
            let path = settings.path(provider.id).map(PathBuf::from);
            let task = if provider.id == AgentKind::Claude {
                let dirs = claude_accounts(&settings, project.as_ref());
                tokio::spawn(async move { claude(runtime, path, dirs).await })
            } else {
                tokio::spawn(async move { runtime.setup(provider.id, path, None).await })
            };
            (provider, task)
        })
        .collect();
    let git = services.git.clone();
    let git = tokio::spawn(async move { git.version().await });
    let gh = root.map(|root| {
        let forge = services.forge.clone();
        tokio::spawn(async move {
            forge
                .status(root, crate::pr::DEFAULT_REMOTE.to_owned())
                .await
        })
    });

    let mut checked = Vec::new();
    for (provider, task) in agents {
        let setup = task.await.unwrap_or_else(|e| AgentSetup {
            path: None,
            executable: None,
            version: None,
            state: SetupState::Broken {
                message: e.to_string(),
            },
            billing: None,
            api_key_in_env: false,
            install: None,
        });
        checked.push(AgentCheck {
            id: provider.id,
            name: provider.name,
            setup,
        });
    }
    let git = match git.await {
        Ok(Ok(version)) => Probe::Checked {
            found: GitTool {
                installed: version.is_some(),
                version,
            },
        },
        Ok(Err(e)) => Probe::Failed { message: e.message },
        Err(e) => Probe::Failed {
            message: e.to_string(),
        },
    };
    let gh = match gh {
        None => Probe::Skipped,
        Some(task) => match task.await {
            Ok(Ok(found)) => Probe::Checked { found },
            Ok(Err(e)) => Probe::Failed { message: e.message },
            Err(e) => Probe::Failed {
                message: e.to_string(),
            },
        },
    };
    let sandbox_switch = services.sandbox.as_ref().and_then(|s| s.switch());
    let sandbox = match services.sandbox.map(|s| s.status()) {
        Some(SandboxStatus::Available { name, gaps }) => SandboxCheck::Available {
            quiet: crate::policy::quiet::trusts_sandbox(&name),
            name,
            gaps,
        },
        Some(SandboxStatus::Unavailable { reason }) => SandboxCheck::Unavailable { reason },
        None => SandboxCheck::Unavailable {
            reason: "this build of Ovra has no sandbox".into(),
        },
    };
    SetupReport {
        agents: checked,
        git,
        gh,
        sandbox,
        sandbox_switch,
    }
}

/// The configuration folders of the Claude accounts a task could run
/// with, in the order they are tried: with a project, only the account its
/// sessions use (`accounts::choose`); without one, every account, the
/// default first, as a new project may use any of them.
fn claude_accounts(settings: &AgentSettings, project: Option<&ProjectId>) -> Vec<Option<PathBuf>> {
    match project {
        Some(project) => {
            let chosen = accounts::choose(settings, project, None).ok();
            vec![chosen.and_then(|c| c.config_dir).map(PathBuf::from)]
        }
        None => settings
            .all_accounts()
            .into_iter()
            .map(|a| a.config_dir.map(PathBuf::from))
            .collect(),
    }
}

/// Claude is ready when one account tasks can use is: another account that
/// is signed out is no problem (Settings > Agents lists each). Only a
/// signed-out account moves on to the next: any other state comes from the
/// program itself, the same for every account. When none is ready, the
/// first one's setup says why.
async fn claude(
    runtime: Arc<dyn AgentRuntime>,
    path: Option<PathBuf>,
    dirs: Vec<Option<PathBuf>>,
) -> AgentSetup {
    let mut dirs = dirs.into_iter();
    let first = runtime
        .setup(AgentKind::Claude, path.clone(), dirs.next().flatten())
        .await;
    if !matches!(
        first.state,
        SetupState::SignedOut | SetupState::SignedOutInSandbox
    ) {
        return first;
    }
    for dir in dirs {
        let setup = runtime.setup(AgentKind::Claude, path.clone(), dir).await;
        if setup.state == SetupState::Ready {
            return setup;
        }
    }
    first
}

#[cfg(test)]
mod tests;
