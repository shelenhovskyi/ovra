//! One runtime made of several: each provider's sessions go to the runtime
//! that names it (ADR 0011, `docs/specs/more-agents.md`).

use std::path::PathBuf;
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::protocol::agents::{
    AgentKind, AgentSetup, ProjectAgentConfig, ProviderInfo, SetupState, ToolCall,
};
use crate::protocol::catalog::Plugin;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{
    AgentHost, AgentRuntime, AgentSpec, BoxFuture, CloudSend, CloudSession, CloudStart,
    MarketListing, PluginAccount, ProfileNetwork, Result, RunningAgent,
};

/// Forwards each call to the runtime of its provider. Where two runtimes
/// name the same provider, the first one listed serves it.
#[derive(Debug)]
pub struct AgentRuntimes {
    runtimes: Vec<Arc<dyn AgentRuntime>>,
}

impl AgentRuntimes {
    pub fn new(runtimes: Vec<Arc<dyn AgentRuntime>>) -> Self {
        Self { runtimes }
    }

    fn of(&self, agent: AgentKind) -> Option<&Arc<dyn AgentRuntime>> {
        self.runtimes
            .iter()
            .find(|r| r.providers().iter().any(|p| p.id == agent))
    }
}

fn unknown(agent: AgentKind) -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        format!("Ovra cannot start {agent:?} agents here"),
    )
}

impl AgentRuntime for AgentRuntimes {
    fn providers(&self) -> Vec<ProviderInfo> {
        let mut all: Vec<ProviderInfo> = Vec::new();
        for info in self.runtimes.iter().flat_map(|r| r.providers()) {
            if !all.iter().any(|p| p.id == info.id) {
                all.push(info);
            }
        }
        all
    }

    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>> {
        match self.of(spec.agent) {
            Some(runtime) => runtime.start(spec, host),
            None => Err(unknown(spec.agent)),
        }
    }

    fn setup(
        &self,
        agent: AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
    ) -> BoxFuture<'_, AgentSetup> {
        match self.of(agent) {
            Some(runtime) => runtime.setup(agent, path, config_dir),
            None => Box::pin(async move {
                AgentSetup {
                    path: path.map(|p| p.to_string_lossy().into_owned()),
                    executable: None,
                    version: None,
                    state: SetupState::Broken {
                        message: unknown(agent).message,
                    },
                    billing: None,
                    api_key_in_env: false,
                    install: None,
                }
            }),
        }
    }

    /// Every runtime's items. A project only one runtime has configuration
    /// for keeps that runtime's fingerprint, so trust given before a second
    /// provider existed still applies.
    fn project_config(&self, root: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        Box::pin(async move {
            let mut found = Vec::new();
            for runtime in &self.runtimes {
                let config = runtime.project_config(root.clone()).await?;
                if config != ProjectAgentConfig::default() {
                    found.push(config);
                }
            }
            Ok(match found.len() {
                0 => ProjectAgentConfig::default(),
                1 => found.remove(0),
                _ => {
                    let mut hash = Sha256::new();
                    for config in &found {
                        hash.update(config.fingerprint.as_bytes());
                        hash.update([0]);
                    }
                    ProjectAgentConfig {
                        fingerprint: format!("{:x}", hash.finalize()),
                        items: found.into_iter().flat_map(|c| c.items).collect(),
                    }
                }
            })
        })
    }

    /// Every runtime's plugins, each agent's from the runtime that serves
    /// it.
    fn plugins(&self, config_dir: Option<PathBuf>) -> BoxFuture<'_, Vec<Plugin>> {
        Box::pin(async move {
            let mut all = Vec::new();
            for runtime in &self.runtimes {
                let found = runtime.plugins(config_dir.clone()).await;
                all.extend(found.into_iter().filter(|p| {
                    self.of(p.agent)
                        .is_some_and(|served| Arc::ptr_eq(served, runtime))
                }));
            }
            all
        })
    }

    /// Claude's runtime's: only Claude has them.
    fn own_servers(
        &self,
        config_dir: Option<PathBuf>,
        root: PathBuf,
    ) -> BoxFuture<'_, Vec<crate::services::OwnServer>> {
        Box::pin(async move {
            match self.of(AgentKind::Claude) {
                Some(runtime) => runtime.own_servers(config_dir, root).await,
                None => Vec::new(),
            }
        })
    }

    fn market(
        &self,
        agent: AgentKind,
        account: PluginAccount,
    ) -> BoxFuture<'_, Result<MarketListing>> {
        match self.of(agent) {
            Some(runtime) => runtime.market(agent, account),
            None => Box::pin(async move { Err(unknown(agent)) }),
        }
    }

    fn install_plugin(
        &self,
        agent: AgentKind,
        account: PluginAccount,
        id: String,
        accept: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        match self.of(agent) {
            Some(runtime) => runtime.install_plugin(agent, account, id, accept),
            None => Box::pin(async move { Err(unknown(agent)) }),
        }
    }

    fn add_marketplace(
        &self,
        agent: AgentKind,
        account: PluginAccount,
        source: String,
    ) -> BoxFuture<'_, Result<()>> {
        match self.of(agent) {
            Some(runtime) => runtime.add_marketplace(agent, account, source),
            None => Box::pin(async move { Err(unknown(agent)) }),
        }
    }

    fn aside(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        match self.of(spec.agent) {
            Some(runtime) => runtime.aside(spec),
            None => Box::pin(async move { Err(unknown(spec.agent)) }),
        }
    }

    fn answer_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        match self.of(spec.agent) {
            Some(runtime) => runtime.answer_once(spec),
            None => Box::pin(async move { Err(unknown(spec.agent)) }),
        }
    }

    fn answer_streaming(
        &self,
        spec: AgentSpec,
        partial: crate::services::Partial,
    ) -> BoxFuture<'_, Result<String>> {
        match self.of(spec.agent) {
            Some(runtime) => runtime.answer_streaming(spec, partial),
            None => Box::pin(async move { Err(unknown(spec.agent)) }),
        }
    }

    fn converse(
        &self,
        spec: AgentSpec,
        partial: crate::services::Partial,
    ) -> BoxFuture<'_, Result<crate::services::Conversed>> {
        match self.of(spec.agent) {
            Some(runtime) => runtime.converse(spec, partial),
            None => Box::pin(async move { Err(unknown(spec.agent)) }),
        }
    }

    fn ask_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        match self.of(spec.agent) {
            Some(runtime) => runtime.ask_once(spec),
            None => Box::pin(async move { Err(unknown(spec.agent)) }),
        }
    }

    /// Claude's runtime starts its cloud sessions (ADR 0034).
    fn cloud_start(&self, start: CloudStart) -> BoxFuture<'_, Result<CloudSession>> {
        match self.of(AgentKind::Claude) {
            Some(runtime) => runtime.cloud_start(start),
            None => Box::pin(async { Err(unknown(AgentKind::Claude)) }),
        }
    }

    fn cloud_send(&self, send: CloudSend) -> BoxFuture<'_, Result<()>> {
        match self.of(AgentKind::Claude) {
            Some(runtime) => runtime.cloud_send(send),
            None => Box::pin(async { Err(unknown(AgentKind::Claude)) }),
        }
    }

    fn tool_call(&self, agent: AgentKind, name: &str, input: &serde_json::Value) -> ToolCall {
        self.of(agent)
            .map(|r| r.tool_call(agent, name, input))
            .unwrap_or_default()
    }

    fn sign_in(
        &self,
        agent: AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        network: ProfileNetwork,
    ) -> BoxFuture<'_, Result<()>> {
        match self.of(agent) {
            Some(runtime) => runtime.sign_in(agent, path, config_dir, network),
            None => Box::pin(async move { Err(unknown(agent)) }),
        }
    }

    fn account_dir(&self, config_dir: Option<PathBuf>) -> Option<PathBuf> {
        self.of(AgentKind::Claude)?.account_dir(config_dir)
    }

    fn config_dirs(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        // Accounts are Claude's only (docs/specs/more-agents.md).
        match self.of(AgentKind::Claude) {
            Some(runtime) => runtime.config_dirs(),
            None => Box::pin(async { Vec::new() }),
        }
    }
}

#[cfg(test)]
mod tests;
