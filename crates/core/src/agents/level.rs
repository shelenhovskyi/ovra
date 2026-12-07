//! `agents.set_level`: the person sets a task's model, effort and context
//! (`docs/specs/model-effort.md`). Every Claude session of the task takes
//! it, a running one from its next message, and the coordinator no longer
//! picks for its parts.

use super::requests::{Ctx, check_model};
use crate::protocol::agents::{AgentKind, AgentModel, SessionId};
use crate::protocol::levels::{AgentContext, Level, LevelBy, LevelPick};
use crate::protocol::{ErrorCode, ProtocolError};

/// Sets `level` on every session of `session`'s task, as the person's pick.
/// Checks first: a refusal changes nothing.
pub(super) fn set(ctx: &Ctx<'_>, session: &SessionId, level: Level) -> Result<(), ProtocolError> {
    let sessions = ctx.sessions;
    let agent = sessions.find(session, |s| s.info().agent)?;
    check_model(agent, level)?;
    let long_ok = matches!(
        level.model,
        Some(AgentModel::Fable | AgentModel::Opus | AgentModel::Sonnet)
    );
    if level.context == AgentContext::Long && !long_ok {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a long context needs Fable, Opus or Sonnet",
        ));
    }
    let core = sessions
        .core()
        .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down"))?;
    let pick = Some(LevelPick {
        by: LevelBy::Person,
        why: None,
    });
    // The task's sessions as listed now; a part still being set up reads
    // its coordinator's level when it starts, so it may miss a change made
    // meanwhile, as with `agents.set_access`. Only Claude's sessions take
    // a level: a Gemini or Codex coordinator keeps none.
    let changed = crate::orchestration::with_task_sessions(&core, session, |task| {
        let mut changed = Vec::new();
        for id in task {
            let set = sessions.find(id, |s| {
                if s.info().agent != AgentKind::Claude {
                    return None;
                }
                s.set_level(level, pick.clone())
                    .map(|told| (told, s.process()))
            });
            changed.extend(set.ok().flatten());
        }
        changed
    });
    for (told, process) in changed {
        ctx.sink.emit(told);
        // One that cannot change while it runs (a terminal) takes it at
        // its next start.
        if let Some(process) = process {
            let _ = process.set_level(level);
        }
    }
    Ok(())
}
