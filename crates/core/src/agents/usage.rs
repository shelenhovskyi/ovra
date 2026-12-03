//! Usage displays the person turned on in Settings: what fills a running
//! session's context, and how much of the plan is used. Both ask the agent
//! itself, only when a client asks.

use super::requests::Ctx;
use crate::protocol::agents::{AgentKind, ContextBreakdown, PlanWindow, SessionId};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::RunningAgent;
use std::sync::Arc;

type Result<T> = std::result::Result<T, ProtocolError>;

fn running(ctx: &Ctx<'_>, session: &SessionId) -> Result<Arc<dyn RunningAgent>> {
    ctx.sessions
        .find(session, |s| {
            s.process()
                .filter(|_| !s.stopping() && !s.status().is_ended())
        })?
        .ok_or_else(|| ProtocolError::new(ErrorCode::Conflict, "the task is not running"))
}

pub(crate) async fn context(ctx: &Ctx<'_>, session: &SessionId) -> Result<ContextBreakdown> {
    running(ctx, session)?.context().await
}

pub(crate) async fn plan(ctx: &Ctx<'_>, session: Option<&SessionId>) -> Result<Vec<PlanWindow>> {
    let process = match session {
        Some(session) => running(ctx, session)?,
        None => ctx.sessions.any_running(AgentKind::Claude).ok_or_else(|| {
            ProtocolError::new(ErrorCode::Unavailable, "no task is running to ask")
        })?,
    };
    process.plan_usage().await
}
