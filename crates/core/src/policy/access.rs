//! Access levels (ADR 0019). `Policy::new_tasks` is another name for the
//! project's two switches: what is stored and recorded never carries a
//! level ([`plain`]), and a level a client sends can only become a pair of
//! switches the same request could have sent itself ([`kept`]). A task's
//! own level stands in for those switches when its calls are decided
//! ([`for_task`]).

use crate::protocol::policy::{AccessLevel, Policy};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::SandboxStatus;

/// The rule name bypass decides by, in the activity log.
pub(crate) const BYPASS_RULE: &str = "bypass";
/// The rule of a call Claude's auto mode classifier decides (ADR 0032).
pub(crate) const CLASSIFIER_RULE: &str = "auto mode";

/// The level of the project's new tasks. `full_access` without `auto`, as
/// Full access was stored, is Auto: it read as Auto (ADR 0032, 2026-12-07)
/// and is no longer a level of its own.
pub(crate) fn level(policy: &Policy) -> AccessLevel {
    if policy.full_access && policy.bypass {
        AccessLevel::Bypass
    } else if policy.full_access {
        AccessLevel::Auto
    } else {
        AccessLevel::from_switches(policy.quiet, policy.ask_commands)
    }
}

/// Whether a Claude task's agent at `level` is decided as at Auto, by
/// Claude's own auto mode (ADR 0032, "Edit files, Work alone and Full
/// access read as Auto"): Auto itself, and Edit files and Work alone
/// where no sandbox holds the agent (`unsandboxed`). Their own rules read
/// a command's text: anything they do not know asks, which is why plain
/// reads (`git log --format=…`) and the person's own tools kept asking.
/// Where a sandbox holds the agent, Edit files and Work alone keep their
/// rules: the sandbox contains what they let run.
pub(crate) fn reads_as_auto(level: AccessLevel, unsandboxed: bool) -> bool {
    match level {
        AccessLevel::Auto => true,
        AccessLevel::EditFiles | AccessLevel::WorkAlone => unsandboxed,
        AccessLevel::AskFirst | AccessLevel::Bypass => false,
    }
}

/// The highest level this core gives ([`crate::Core::level_cap`]); for a
/// core shutting down, the level that asks.
pub(crate) fn cap(core: Option<&crate::Core>) -> AccessLevel {
    core.map_or(AccessLevel::AskFirst, crate::Core::level_cap)
}

/// `bad_request` for a level this core never gives: above Auto on a
/// remote machine without "Bypass on this machine" ([`cap`]).
pub(crate) fn check(core: Option<&crate::Core>, level: AccessLevel) -> Result<(), ProtocolError> {
    if core.is_none() && level > AccessLevel::AskFirst {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "Ovra is shutting down",
        ));
    }
    if level > cap(core) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "bypass is given on a remote machine only with its Bypass switch",
        ));
    }
    Ok(())
}

/// `policy` as it decides the calls of a session whose task has `level`:
/// the level's switches instead of the project's; the project's own
/// without one. Rules and the other switches are the project's. Full
/// access and bypass decide on Work alone's switches, then on their own.
pub(crate) fn for_task(mut policy: Policy, level: Option<AccessLevel>) -> Policy {
    if let Some(level) = level {
        // Full access decides on Work alone's switches, then on its own
        // (`policy::full`).
        (policy.quiet, policy.ask_commands) = level.switches().unwrap_or((true, false));
        policy.full_access = level.outside_sandbox();
        policy.bypass = level == AccessLevel::Bypass;
        policy.auto = level == AccessLevel::Auto;
    }
    policy
}

/// The levels a task may be given, from the strictest: Ask first, Auto
/// and Bypass, like Claude's own modes; Edit files and Work alone only
/// where a sandbox holds the agents ([`Here::sandboxed`]).
const LEVELS: [AccessLevel; 5] = [
    AccessLevel::AskFirst,
    AccessLevel::EditFiles,
    AccessLevel::WorkAlone,
    AccessLevel::Auto,
    AccessLevel::Bypass,
];

/// What this machine gives, for what clients are shown.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Here {
    /// The highest level ([`crate::Core::level_cap`]).
    pub(crate) cap: AccessLevel,
    /// A sandbox holds the agents: Edit files and Work alone keep rules of
    /// their own. Where none does they read as Auto
    /// (`agents::no_working_sandbox`), so they are not offered
    /// and show as Auto.
    pub(crate) sandboxed: bool,
}

impl Here {
    pub(crate) fn of(core: &crate::Core) -> Self {
        Self {
            cap: core.level_cap(),
            sandboxed: !crate::agents::no_working_sandbox(core),
        }
    }

    /// `level` as it runs here, and as the person sees it.
    fn as_run(self, level: AccessLevel) -> AccessLevel {
        let level = if reads_as_auto(level, !self.sandboxed) {
            AccessLevel::Auto
        } else {
            level
        };
        level.min(self.cap)
    }
}

/// `policy` as clients see it: with the level it means here and the
/// levels this core gives ([`Here`]).
pub(super) fn shown(mut policy: Policy, here: Here) -> Policy {
    // A level the machine's switch no longer gives shows as what new
    // tasks get instead.
    policy.new_tasks = Some(here.as_run(level(&policy)));
    policy.levels = LEVELS
        .iter()
        .copied()
        .filter(|l| *l <= here.cap)
        .filter(|l| here.sandboxed || !matches!(l, AccessLevel::EditFiles | AccessLevel::WorkAlone))
        .collect();
    policy
}

/// `policy` as it is stored and compared: the switches alone.
pub(super) fn plain(mut policy: Policy) -> Policy {
    policy.new_tasks = None;
    policy.levels = Vec::new();
    policy
}

/// The policy of a project added now: with `auto` (the person's own app,
/// ADR 0032) Auto, else Work alone where a sandbox quiet mode trusts is
/// on and Edit files where none is (ADR 0019, D1); the level opt-in on and
/// saved answers off without a trusted sandbox. Marked as suggested.
pub(crate) fn suggested(sandbox: Option<&SandboxStatus>, auto: bool) -> Policy {
    let trusted = trusts(sandbox);
    let level = if auto {
        AccessLevel::Auto
    } else if trusted {
        AccessLevel::WorkAlone
    } else {
        AccessLevel::EditFiles
    };
    at(level, trusted)
}

/// The policy of a project a clone added (`projects.clone`, an `ovra://`
/// link's included): its code came from elsewhere and the person has not
/// trusted it yet, so it never starts at Auto. Work alone where a sandbox
/// quiet mode trusts holds the agents; Ask first where none does, as
/// Edit files and Work alone read as Auto there (ADR 0032). Marked as
/// suggested. The person raises it as any level; the
/// opt-in is on without a trusted sandbox, as for an added project.
pub(crate) fn suggested_cloned(sandbox: Option<&SandboxStatus>) -> Policy {
    let trusted = trusts(sandbox);
    let level = if trusted {
        AccessLevel::WorkAlone
    } else {
        AccessLevel::AskFirst
    };
    at(level, trusted)
}

/// `stored` kept at most at `cloned`'s level, for a project a clone put
/// new code into: its rules stay, a higher level goes.
pub(crate) fn at_most_cloned(stored: Policy, cloned: Policy) -> Policy {
    if level(&stored) <= level(&cloned) {
        return stored;
    }
    Policy {
        rules: stored.rules,
        ..cloned
    }
}

fn trusts(sandbox: Option<&SandboxStatus>) -> bool {
    matches!(sandbox, Some(SandboxStatus::Available { name, .. })
        if super::quiet::trusts_sandbox(name))
}

/// `level` as the core suggests it, with the opt-in and saved answers off
/// without a `trusted` sandbox.
fn at(level: AccessLevel, trusted: bool) -> Policy {
    let (quiet, ask_commands) = level.switches().unwrap_or((true, false));
    Policy {
        quiet,
        ask_commands,
        unsandboxed: !trusted,
        saved_answers: (!trusted).then_some(false),
        full_access: level.outside_sandbox(),
        auto: level == AccessLevel::Auto,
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
pub(super) fn kept(asked: Policy, stored: &Policy, here: Here) -> Result<Policy, ProtocolError> {
    let bad = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why));
    let mut policy = plain(asked.clone());
    // Commands without a sandbox come only with the level opt-in: one
    // stored without it could come back on without the second press.
    policy.unsandboxed_commands &= policy.unsandboxed;
    let switched = (policy.quiet, policy.ask_commands) != (stored.quiet, stored.ask_commands);
    // Full access and bypass are set only by naming them: a client that
    // does not know the fields keeps them, unless it changed the switches
    // itself.
    policy.full_access = stored.full_access && !switched;
    policy.bypass = stored.bypass && policy.full_access;
    policy.auto = stored.auto && policy.full_access;
    let Some(wanted) = asked.new_tasks else {
        return Ok(policy);
    };
    // As shown: Edit files that shows as Auto stays Edit files when Auto
    // comes back, so a sandbox turned on later finds the stricter level;
    // and Bypass a remote machine's switch caps to Auto stays stored (the
    // cap holds at every use), so the switch turned on again finds it.
    if wanted == level(stored) || wanted == here.as_run(level(stored)) {
        policy.full_access = stored.full_access;
        policy.bypass = stored.bypass;
        policy.auto = stored.auto;
        return Ok(policy);
    }
    if switched && AccessLevel::from_switches(policy.quiet, policy.ask_commands) != wanted {
        return bad("new_tasks and the quiet and ask_commands switches name different levels");
    }
    (policy.quiet, policy.ask_commands) = wanted.switches().unwrap_or((true, false));
    policy.full_access = wanted.outside_sandbox();
    policy.bypass = wanted == AccessLevel::Bypass;
    policy.auto = wanted == AccessLevel::Auto;
    Ok(policy)
}

#[cfg(test)]
mod tests;
