//! `agents.set_access`: the person sets a task's access level (ADR 0019).
//! The level decides the task's next calls; a request already waiting
//! stays waiting unless the person named it. A project made stricter
//! lowers its running tasks to its level ([`clamp`]).

use super::requests::Ctx;
use crate::protocol::agents::SessionId;
use crate::protocol::audit::{AuditEvent, DecidedBy};
use crate::protocol::permissions::{Decision, PermissionAnswer, PermissionId, PermissionsEvent};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};

/// Sets `level` on every session of `session`'s task, then allows the
/// requests of `run_waiting` once, as `by`. Checks everything first: a
/// refusal changes nothing.
pub(super) fn set(
    ctx: &Ctx<'_>,
    session: &SessionId,
    level: AccessLevel,
    run_waiting: &[PermissionId],
    by: DecidedBy,
) -> Result<(), ProtocolError> {
    crate::policy::access::check(ctx.sessions.core().as_ref(), level)?;
    let sessions = ctx.sessions;
    // Known, or `not_found`.
    let project = sessions.find(session, |s| s.info().project)?;
    let core = sessions
        .core()
        .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down"))?;
    // With the task list held, so a part set up meanwhile either is listed
    // here or takes the new level when it joins.
    let changed = crate::orchestration::with_task_caps(&core, session, |task| {
        let pending = sessions.permissions.pending();
        for id in run_waiting {
            let waits = pending
                .iter()
                .any(|r| &r.id == id && task.iter().any(|(s, _)| s == &r.session));
            if !waits {
                return Err(bad(format!(
                    "permission request {} is not waiting in this task; nothing changed",
                    id.0
                )));
            }
        }
        let mut changed = Vec::new();
        for (id, cap) in task {
            // A part made from a template never goes above its most.
            let level = cap.map_or(level, |cap| crate::team::parts::lower(level, cap));
            // A part that is gone has nothing left to decide.
            let set = sessions.find(id, |s| {
                s.set_access(level)
                    .map(|from| (id.clone(), from, level, s.told(s.status().clone())))
            });
            changed.extend(set.ok().flatten());
        }
        Ok(changed)
    })?;
    for (id, from, level, told) in changed {
        ctx.sink.emit(told);
        // A level that needs another launch holds at once.
        let host = super::AgentHost::new(
            id.clone(),
            project.clone(),
            sessions.clone(),
            ctx.sink.clone(),
        );
        super::relaunch::after_level(&host, level);
        let event = AuditEvent::AccessChanged {
            from,
            level,
            phone: by.phone(),
        };
        crate::audit::record(&core, &project, Some(&id), event);
    }
    for id in run_waiting {
        // Answered meanwhile: nothing is left to run.
        let answered = sessions
            .permissions
            .answer(id, PermissionAnswer::allow(), by.clone());
        if answered {
            ctx.sink.emit(PermissionsEvent::Resolved {
                id: id.clone(),
                decision: Decision::Allow,
            });
        }
    }
    Ok(())
}

/// Lowers every session of `project` whose level is looser than `level`
/// to it, ended ones too (one may resume): a project made stricter reaches
/// its running tasks at their next call; one made looser never does (ADR
/// 0019).
pub(crate) fn clamp(ctx: &Ctx<'_>, core: &crate::Core, project: &ProjectId, level: AccessLevel) {
    for info in ctx.sessions.list(project) {
        if info.access.is_none_or(|l| l <= level) {
            continue;
        }
        let set = ctx.sessions.find(&info.id, |s| {
            s.set_access(level)
                .map(|from| (from, s.told(s.status().clone())))
        });
        if let Ok(Some((from, told))) = set {
            ctx.sink.emit(told);
            let host = super::AgentHost::new(
                info.id.clone(),
                project.clone(),
                ctx.sessions.clone(),
                ctx.sink.clone(),
            );
            super::relaunch::after_level(&host, level);
            let event = AuditEvent::AccessChanged {
                from,
                level,
                phone: None,
            };
            crate::audit::record(core, project, Some(&info.id), event);
        }
    }
}

fn bad(why: String) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}
