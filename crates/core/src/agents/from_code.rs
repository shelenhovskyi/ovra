//! Calls an agent's script makes to Ovra's tools (`docs/specs/code-mode.md`)
//! get the same checks as the agent's own calls, before the tool runs.

use super::{AgentHost, ToolRequest, plan};
use crate::protocol::audit::DecidedBy;
use crate::protocol::permissions::Decision;

impl AgentHost {
    /// Decides the script's call `tool` (an `mcp__ovra__` tool) as a
    /// direct call would be, records the verdict and returns why it is
    /// refused, if it is. A stopping or ended session's script stops here.
    pub(crate) async fn decide_from_code(&self, tool: &ToolRequest) -> Result<(), String> {
        let gone = self
            .sessions
            .find(&self.session, |s| s.stopping() || s.status().is_ended())
            .unwrap_or(true);
        let refused = if gone {
            Some("the session was stopped".to_owned())
        } else {
            self.outside_research(tool)
                .or_else(|| self.walled_off(tool))
                .or_else(|| self.outside_coordinator(tool))
                .or_else(|| self.claimed_by_other(tool))
                .or_else(|| (self.plan_hold(tool) != plan::Hold::None).then(Self::plan_refusal))
        };
        if let Some(why) = refused {
            self.audit_tool(tool, false, DecidedBy::Role).await;
            return Err(why);
        }
        let Some(name) = tool
            .name
            .strip_prefix(crate::orchestration::IDE_TOOL_PREFIX)
        else {
            self.audit_tool(tool, false, DecidedBy::Role).await;
            return Err(format!("{} is not one of Ovra's tools", tool.name));
        };
        let Some(core) = self.sessions.core() else {
            return Err("Ovra is shutting down".to_owned());
        };
        let answer = crate::orchestration::decide(&core, &self.session, name, &tool.input);
        let allowed = answer.decision == Decision::Allow;
        self.audit_tool(tool, allowed, DecidedBy::Role).await;
        if allowed {
            Ok(())
        } else {
            Err(answer
                .message
                .unwrap_or_else(|| format!("{name} is not allowed here")))
        }
    }
}
