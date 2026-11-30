//! Claude sessions that start in a terminal instead of over `claude -p`
//! (`docs/specs/claude-terminal-fallback.md`): the person turns it on, and
//! the provider then counts with what its terminal sessions can do.

use crate::protocol::ProtocolError;
use crate::protocol::agents::{AgentKind, AgentSettings, AgentsEvent, ProviderInfo};
use crate::services::{AgentRuntime, EventSink, ProjectStore};

/// The providers as a session would start now. Unreadable settings count
/// as off: the usual start is the one with every guarantee.
pub(crate) fn providers(
    runtime: &dyn AgentRuntime,
    projects: &dyn ProjectStore,
) -> Vec<ProviderInfo> {
    effective(runtime.providers(), on(projects))
}

/// The providers as a session starts with the setting `on`, for a start
/// that read the settings once.
pub(crate) fn providers_as(runtime: &dyn AgentRuntime, on: bool) -> Vec<ProviderInfo> {
    effective(runtime.providers(), on)
}

/// Whether a new session of `agent` starts in a terminal, by `settings`.
pub(crate) fn starts_in(
    runtime: &dyn AgentRuntime,
    settings: &AgentSettings,
    agent: AgentKind,
) -> bool {
    settings.terminal
        && runtime
            .providers()
            .iter()
            .any(|p| p.id == agent && p.terminal.is_some())
}

fn on(projects: &dyn ProjectStore) -> bool {
    projects.agent_settings().is_ok_and(|s| s.terminal)
}

fn effective(list: Vec<ProviderInfo>, on: bool) -> Vec<ProviderInfo> {
    list.into_iter()
        .map(|mut provider| {
            if let (true, Some(terminal)) = (on, provider.terminal) {
                provider.capabilities = terminal;
            }
            provider
        })
        .collect()
}

/// `agents.terminal`.
pub(crate) fn get(projects: &dyn ProjectStore) -> Result<bool, ProtocolError> {
    Ok(projects.agent_settings()?.terminal)
}

/// `agents.set_terminal`: sessions started from now on follow it; running
/// ones keep how they started.
pub(crate) fn set(
    projects: &dyn ProjectStore,
    sink: &EventSink,
    on: bool,
) -> Result<bool, ProtocolError> {
    super::change_settings(projects, |s| {
        s.terminal = on;
        Ok(())
    })?;
    sink.emit(AgentsEvent::TerminalChanged { on });
    Ok(on)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::Capabilities;

    fn claude(terminal: Option<Capabilities>) -> ProviderInfo {
        ProviderInfo {
            id: AgentKind::Claude,
            name: "Claude".into(),
            capabilities: Capabilities {
                approvals: true,
                ..Capabilities::default()
            },
            terminal,
        }
    }

    #[test]
    fn only_a_provider_with_a_terminal_start_changes_when_it_is_on() {
        let terminal = Capabilities {
            resume: true,
            ..Capabilities::default()
        };
        let list = vec![claude(Some(terminal)), claude(None)];
        let on = effective(list.clone(), true);
        assert_eq!(on[0].capabilities, terminal);
        assert!(on[1].capabilities.approvals);
        assert_eq!(effective(list.clone(), false), list);
    }
}
