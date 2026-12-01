//! Access levels (ADR 0019). `Policy::new_tasks` is another name for the
//! project's two switches: what is stored and recorded never carries a
//! level ([`plain`]), and a level a client sends can only become a pair of
//! switches the same request could have sent itself ([`kept`]). A task's
//! own level stands in for those switches when its calls are decided
//! ([`for_task`]).

use crate::protocol::policy::{AccessLevel, Policy};
use crate::protocol::{ErrorCode, ProtocolError};

fn level(policy: &Policy) -> AccessLevel {
    AccessLevel::from_switches(policy.quiet, policy.ask_commands)
}

/// `policy` as it decides the calls of a session whose task has `level`:
/// the level's switches instead of the project's; the project's own
/// without one. Rules and the other switches are the project's. Full
/// access, which nothing grants yet, decides as the strictest level.
pub(crate) fn for_task(mut policy: Policy, level: Option<AccessLevel>) -> Policy {
    if let Some(level) = level {
        (policy.quiet, policy.ask_commands) = level.switches().unwrap_or((false, false));
    }
    policy
}

/// `policy` as clients see it: with the level its switches mean.
pub(super) fn shown(mut policy: Policy) -> Policy {
    policy.new_tasks = Some(level(&policy));
    policy
}

/// `policy` as it is stored and compared: the switches alone.
pub(super) fn plain(mut policy: Policy) -> Policy {
    policy.new_tasks = None;
    policy
}

/// What a `policy.set` of `asked` keeps over `stored`. A level that differs
/// from the stored one sets the two switches. One that does not is what
/// the client read, not a choice: the switches it sent hold, so a client
/// from before levels that sends back what it got changes what it meant to.
pub(super) fn kept(asked: Policy, stored: &Policy) -> Result<Policy, ProtocolError> {
    let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why));
    let Some(wanted) = asked.new_tasks else {
        return Ok(asked);
    };
    let mut policy = plain(asked);
    if wanted == level(stored) {
        return Ok(policy);
    }
    let switched = (policy.quiet, policy.ask_commands) != (stored.quiet, stored.ask_commands);
    if switched && level(&policy) != wanted {
        return bad("new_tasks and the quiet and ask_commands switches name different levels");
    }
    let Some((quiet, ask_commands)) = wanted.switches() else {
        return bad("full access cannot be the level of new tasks yet");
    };
    (policy.quiet, policy.ask_commands) = (quiet, ask_commands);
    Ok(policy)
}

#[cfg(test)]
mod tests;
