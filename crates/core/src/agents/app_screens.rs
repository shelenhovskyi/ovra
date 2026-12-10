//! A session's tool servers' screens (MCP Apps, ADR 0041): what the
//! runtime reports, and how a call a screen makes is decided. A screen's
//! call is a page's, not the agent's: the task's access level does not
//! approve it, and hooks do not run for it.

use super::{AgentHost, ToolRequest};
use crate::policy::offer::Offer;
use crate::protocol::agents::{SandboxNetwork, SandboxReport};
use crate::protocol::audit::DecidedBy;
use crate::protocol::permissions::{PermissionAnswer, PermissionReason};
use crate::protocol::policy::PolicyAction;
use crate::services::ShownScreen;

/// Why the card asks: the screen, not the agent, made the call.
const FROM_SCREEN: &str = "The server's own screen in this task asks, not the agent.";
/// The reason's kind on a screen's card: the phone never answers it, as it
/// never shows the screen (`companion::desktop_only`).
pub(crate) const SCREEN_KIND: &str = "screen";
/// The activity log's note on a screen's call, before the server's name.
const FROM_SCREEN_NOTE: &str = "Asked by the screen of";

impl AgentHost {
    /// A finished tool call brought `shown`'s screen. Where the session's
    /// network is limited, or its sandbox was not reported yet, it waits
    /// for the person's press.
    pub async fn screen_shown(&self, shown: ShownScreen) {
        let Some(core) = self.sessions.core() else {
            return;
        };
        let Ok((sandbox, reported)) = self.sessions.find(&self.session, |s| {
            let info = s.info();
            (info.sandbox, info.sandbox_reported)
        }) else {
            return;
        };
        let ask_first = asks_first(sandbox.as_ref(), reported);
        let server = shown.server.clone();
        if let Err(e) =
            crate::apps::shown(&core, &self.session, &self.project, shown, ask_first).await
        {
            tracing::warn!(%server, error = %e.message, "a tool server's screen was not shown");
        }
    }

    /// The session's servers stopped: its screens are closed.
    pub fn servers_closed(&self) {
        if let Some(core) = self.sessions.core() {
            crate::apps::closed(&core, &self.session);
        }
    }

    /// Decides a call `server`'s screen makes (`tool` is
    /// `mcp__<server>__<name>`), in this order: a deny rule of the
    /// project's Claude settings or of its policy refuses it; input that
    /// names keys or Ovra's data asks with no rule offered; a saved rule
    /// that covers the tool allows it where saved rules count; otherwise
    /// the person is asked on the task's card, titled `title`. The access
    /// level never approves it, and the session's status stays as it is.
    pub(crate) async fn ask_for_screen(
        &self,
        tool: ToolRequest,
        server: &str,
        title: String,
    ) -> PermissionAnswer {
        let note = format!("{FROM_SCREEN_NOTE} {server}");
        let refuse = |text: String, by: DecidedBy| {
            let note = note.clone();
            let tool = &tool;
            async move {
                self.audit_tool_noted(tool, false, by, Some(note)).await;
                PermissionAnswer::deny(text)
            }
        };
        let Some(core) = self.sessions.core() else {
            return PermissionAnswer::deny("Ovra is shutting down");
        };
        let Ok((Some(cwd), config_dir, sandbox)) = self.sessions.find(&self.session, |s| {
            (
                s.launch().map(|l| l.cwd),
                s.spec().and_then(|spec| spec.config_dir),
                s.info().sandbox,
            )
        }) else {
            return refuse("the session ended".to_owned(), DecidedBy::SessionEnded).await;
        };
        let folders: Vec<_> = std::iter::once(cwd.clone())
            .chain(core.root(&self.project).ok())
            .collect();
        // The person's own and the account's settings deny too, as for the
        // agent's call of the same tool.
        let account = core.agent_runtime().account_dir(config_dir);
        match super::claude_deny::all_rules(&core, account, &folders).await {
            Err(why) => {
                let text = format!(
                    "Ovra could not read the deny rules of the project's Claude settings: {why}"
                );
                return refuse(text, DecidedBy::Role).await;
            }
            Ok(rules) => {
                if let Some(rule) = rules.iter().find(|r| denies_mcp(r, server, &tool.name)) {
                    let text = format!("The project's Claude settings deny this ({rule}).");
                    return refuse(text, DecidedBy::Role).await;
                }
            }
        }
        let reason = Some(PermissionReason {
            text: FROM_SCREEN.to_owned(),
            kind: Some(SCREEN_KIND.to_owned()),
        });
        let ask = |always: Option<crate::protocol::policy::Policy>| {
            let tool = &tool;
            let (title, reason, note) = (title.clone(), reason.clone(), note.clone());
            async move {
                let offer = move |cwd: Option<&std::path::Path>,
                                  sandbox: Option<&SandboxReport>| {
                    match (always, cwd) {
                        (Some(policy), Some(cwd)) => crate::policy::offer::offer(
                            &policy, &tool.name, &tool.call, cwd, sandbox,
                        ),
                        _ => Offer::default(),
                    }
                };
                self.ask_person_as(tool, Some(title), reason, offer, true, Some(note))
                    .await
                    .0
            }
        };
        let Ok(policy) = core.project_store().policy(&self.project) else {
            return ask(None).await;
        };
        let decided =
            crate::policy::decide(&policy, &tool.name, &tool.call, &cwd, sandbox.as_ref());
        if let Some((PolicyAction::Deny, rule)) = decided {
            let text = format!("The project's policy refuses this ({rule}).");
            return refuse(text, DecidedBy::Policy { rule }).await;
        }
        let copies = crate::orchestration::led_copies(&core, &self.session);
        let project_copies = core
            .root(&self.project)
            .ok()
            .map(|root| root.join(crate::protected::COPIES_DIR));
        let guard = crate::policy::full::Guard {
            policy: &policy,
            data_dir: core.data_dir(),
            project_copies: project_copies.as_deref(),
            copies: &copies,
            drafts: false,
        };
        if crate::policy::full::mcp_input_asks(&guard, &tool.input, &cwd).is_some() {
            return ask(None).await;
        }
        match decided {
            Some((PolicyAction::Auto, rule)) => {
                self.audit_tool_noted(&tool, true, DecidedBy::Policy { rule }, Some(note))
                    .await;
                PermissionAnswer::allow()
            }
            _ => ask(Some(policy)).await,
        }
    }
}

/// Whether a screen waits for the person's press: the session's network
/// is limited, or its sandbox was not reported yet.
fn asks_first(sandbox: Option<&SandboxReport>, reported: bool) -> bool {
    !reported || sandbox.is_some_and(|s| s.network != SandboxNetwork::Open)
}

/// Whether a deny rule of Claude's settings names `server`'s MCP tool
/// `tool` (`mcp__<server>__<name>`): the whole server (`mcp__<server>`,
/// `mcp__<server>__*`) or the tool, ignoring case.
fn denies_mcp(rule: &str, server: &str, tool: &str) -> bool {
    let rule = rule.trim().to_lowercase();
    let whole = format!("{}{server}", crate::policy::MCP_PREFIX).to_lowercase();
    rule == tool.to_lowercase() || rule == whole || rule == format!("{whole}__*")
}

#[cfg(test)]
mod tests {
    use crate::protocol::agents::{SandboxNetwork, SandboxReport};

    #[test]
    fn a_screen_runs_at_once_only_where_the_agent_reaches_the_web_itself() {
        let boxed = |network| SandboxReport {
            name: "test".into(),
            network,
            gaps: Vec::new(),
        };
        assert!(super::asks_first(None, false));
        assert!(!super::asks_first(None, true));
        assert!(!super::asks_first(Some(&boxed(SandboxNetwork::Open)), true));
        assert!(super::asks_first(Some(&boxed(SandboxNetwork::Proxy)), true));
        assert!(super::asks_first(
            Some(&boxed(SandboxNetwork::Blocked)),
            true
        ));
    }

    #[test]
    fn a_deny_rule_names_the_server_or_the_tool() {
        for rule in [
            "mcp__docs",
            "MCP__docs__*",
            "mcp__docs__chart",
            " mcp__docs__Chart ",
        ] {
            assert!(
                super::denies_mcp(rule, "docs", "mcp__docs__chart"),
                "{rule}"
            );
        }
        for rule in [
            "mcp__doc",
            "mcp__docs__other",
            "mcp__docsx",
            "Bash",
            "mcp__*",
        ] {
            assert!(
                !super::denies_mcp(rule, "docs", "mcp__docs__chart"),
                "{rule}"
            );
        }
        // A server whose name holds `__` is still named whole.
        assert!(super::denies_mcp("mcp__a__b", "a__b", "mcp__a__b__refresh"));
    }
}
