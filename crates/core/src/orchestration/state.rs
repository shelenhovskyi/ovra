//! Whether an agent of a task is still at work: the one rule the core goes
//! by (`docs/specs/flow-state.md`, A). The window's twin is `atWork` in
//! `ui/src/kit/status.ts`; both are checked against
//! `docs/specs/flow-state.cases.json`.

use crate::Core;
use crate::protocol::agents::{AgentStatus, SessionId};

/// The rule itself. `background`: work it left running in the background
/// (a watch is no work); `plan_wait`: it waits for its plan's limit or a
/// passing failure and goes on by itself; `setup_failed`: its copy could
/// not be set up, so it waits for the person, not for work.
pub(super) fn at_work_of(
    status: &AgentStatus,
    background: bool,
    plan_wait: bool,
    setup_failed: bool,
) -> bool {
    match status {
        AgentStatus::Stopped => false,
        _ if plan_wait => true,
        AgentStatus::Queued
        | AgentStatus::Starting
        | AgentStatus::Working
        | AgentStatus::WaitingForApproval => true,
        AgentStatus::Preparing => !setup_failed,
        AgentStatus::Idle => background,
        AgentStatus::Failed { .. } => false,
    }
}

/// Whether `session` is still at work, by [`at_work_of`].
pub(super) fn at_work(core: &Core, session: &SessionId) -> bool {
    let setup_failed = super::prepare::failed(&core.orchestration_state().lock(), session);
    core.sessions()
        .find(session, |s| {
            let status = s.status().clone();
            let background = status == AgentStatus::Idle && s.busy();
            let plan_wait = s.info().plan_wait_ms.is_some();
            at_work_of(&status, background, plan_wait, setup_failed)
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(serde::Deserialize)]
    struct Case {
        status: String,
        background: bool,
        plan_wait: bool,
        setup_failed: bool,
        at_work: bool,
    }

    #[test]
    fn the_rule_meets_the_window_s_table() {
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../../docs/specs/flow-state.cases.json"))
                .unwrap_or_default();
        assert!(cases.len() > 10);
        for c in cases {
            let status = match c.status.as_str() {
                "failed" => AgentStatus::Failed {
                    message: "x".into(),
                },
                other => serde_json::from_value(serde_json::json!({ "state": other }))
                    .unwrap_or_else(|e| panic!("{other}: {e}")),
            };
            assert_eq!(
                at_work_of(&status, c.background, c.plan_wait, c.setup_failed),
                c.at_work,
                "{} background {} plan_wait {} setup_failed {}",
                c.status,
                c.background,
                c.plan_wait,
                c.setup_failed
            );
        }
    }
}
