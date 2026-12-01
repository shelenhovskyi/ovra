//! Access levels (ADR 0019). `Policy::new_tasks` is another name for the
//! project's two switches: what is stored and recorded never carries a
//! level ([`plain`]), and a level a client sends can only become a pair of
//! switches the same request could have sent itself ([`kept`]). A task's
//! own level stands in for those switches when its calls are decided
//! ([`for_task`]).

use crate::protocol::policy::{AccessLevel, Policy};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::SandboxStatus;

/// The level of the project's new tasks.
pub(crate) fn level(policy: &Policy) -> AccessLevel {
    if policy.full_access {
        AccessLevel::FullAccess
    } else {
        AccessLevel::from_switches(policy.quiet, policy.ask_commands)
    }
}

/// `bad_request` for a level this core never gives: full access on a
/// remote machine (or a core shutting down).
pub(crate) fn check(core: Option<&crate::Core>, level: AccessLevel) -> Result<(), ProtocolError> {
    let remote = core.is_none_or(crate::Core::on_remote_machine);
    if level == AccessLevel::FullAccess && remote {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "full access is never given on a remote machine",
        ));
    }
    Ok(())
}

/// `policy` as it decides the calls of a session whose task has `level`:
/// the level's switches instead of the project's; the project's own
/// without one. Rules and the other switches are the project's. Full
/// access decides on Work alone's switches and then by `policy::full`.
pub(crate) fn for_task(mut policy: Policy, level: Option<AccessLevel>) -> Policy {
    if let Some(level) = level {
        // Full access decides on Work alone's switches, then on its own
        // (`policy::full`).
        (policy.quiet, policy.ask_commands) = level.switches().unwrap_or((true, false));
        policy.full_access = level == AccessLevel::FullAccess;
    }
    policy
}

/// The levels a task may be given, from the strictest.
const LEVELS: [AccessLevel; 4] = [
    AccessLevel::AskFirst,
    AccessLevel::EditFiles,
    AccessLevel::WorkAlone,
    AccessLevel::FullAccess,
];

/// `policy` as clients see it: with the level it means and the levels
/// this core gives (no full access on a remote machine).
pub(super) fn shown(mut policy: Policy, remote: bool) -> Policy {
    policy.new_tasks = Some(level(&policy));
    policy.levels = LEVELS
        .iter()
        .copied()
        .filter(|l| !(remote && *l == AccessLevel::FullAccess))
        .collect();
    policy
}

/// `policy` as it is stored and compared: the switches alone.
pub(super) fn plain(mut policy: Policy) -> Policy {
    policy.new_tasks = None;
    policy.levels = Vec::new();
    policy
}

/// The policy of a project added now (ADR 0019, D1): Work alone where a
/// sandbox quiet mode trusts is on, else Edit files with the level opt-in
/// on and saved answers off. Marked as suggested.
pub(crate) fn suggested(sandbox: Option<&SandboxStatus>) -> Policy {
    let trusted = matches!(sandbox, Some(SandboxStatus::Available { name, .. })
        if super::quiet::trusts_sandbox(name));
    let level = if trusted {
        AccessLevel::WorkAlone
    } else {
        AccessLevel::EditFiles
    };
    let (quiet, ask_commands) = level.switches().unwrap_or_default();
    Policy {
        quiet,
        ask_commands,
        unsandboxed: !trusted,
        saved_answers: (!trusted).then_some(false),
        suggested: true,
        ..Policy::default()
    }
}

/// `policy` with `suggested` as kept over `stored`: only while the level,
/// the opt-in and saved answers stay as the core chose them.
pub(super) fn still_suggested(mut policy: Policy, stored: &Policy) -> Policy {
    policy.suggested = stored.suggested
        && level(&policy) == level(stored)
        && policy.unsandboxed == stored.unsandboxed
        && policy.saved_answers() == stored.saved_answers()
        && policy.unsandboxed_commands == stored.unsandboxed_commands;
    policy
}

/// What a `policy.set` of `asked` keeps over `stored`. A level that differs
/// from the stored one sets the two switches. One that does not is what
/// the client read, not a choice: the switches it sent hold, so a client
/// from before levels that sends back what it got changes what it meant to.
pub(super) fn kept(asked: Policy, stored: &Policy) -> Result<Policy, ProtocolError> {
    let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why));
    let mut policy = plain(asked.clone());
    // Commands without a sandbox come only with the level opt-in: one
    // stored without it could come back on without the second press.
    policy.unsandboxed_commands &= policy.unsandboxed;
    let switched = (policy.quiet, policy.ask_commands) != (stored.quiet, stored.ask_commands);
    // Full access is set only by naming it: a client that does not know
    // the field keeps it, unless it changed the switches itself.
    policy.full_access = stored.full_access && !switched;
    let Some(wanted) = asked.new_tasks else {
        return Ok(policy);
    };
    if wanted == level(stored) {
        policy.full_access = stored.full_access;
        return Ok(policy);
    }
    if switched && AccessLevel::from_switches(policy.quiet, policy.ask_commands) != wanted {
        return bad("new_tasks and the quiet and ask_commands switches name different levels");
    }
    (policy.quiet, policy.ask_commands) = wanted.switches().unwrap_or((true, false));
    policy.full_access = wanted == AccessLevel::FullAccess;
    Ok(policy)
}

#[cfg(test)]
mod tests;
