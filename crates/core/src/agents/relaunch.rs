//! A new access level that needs another launch of a running agent: in or
//! out of the sandbox, in Claude's auto mode or not (ADR 0032). The level
//! decides Ovra's own checks at once, but the agent's process keeps how it
//! was started, so a part raised to Full access still ran in the sandbox
//! and still asked (2026-12-07). The next message to it once its turn has
//! ended (the person's, its lead's, an answer on its board) starts it
//! again in its own conversation, with a note, so nobody has to stop it
//! and start another. A turn that has ended stays undisturbed until then:
//! its review and checks go on.

use super::AgentHost;
use super::requests::{Ctx, Parts, RunsAs, runs_as};
use crate::protocol::agents::{AgentStatus, MessageFrom, SessionId};
use crate::protocol::policy::AccessLevel;
use crate::services::ToolRole;

/// What the agent reads as it starts again.
pub(crate) const NOTE: &str = "Ovra started you again so that your new access applies.\n\
     Your task's access level changed while you worked. If something was refused or blocked \
     before, try it again now. If you had finished, say so in one line.";

/// A session's launch for a new access level.
#[derive(Debug, Default)]
pub(crate) struct Relaunch {
    /// Waits for the next message.
    waits: bool,
    /// Stopped to start again with these words: the stop starts it.
    with: Option<Parts>,
    /// How this run was launched.
    ran: Option<RunsAs>,
}

impl Relaunch {
    pub(crate) fn under_way(&self) -> bool {
        self.with.is_some()
    }
    /// This run was launched `as`.
    pub(super) fn ran(&mut self, runs: RunsAs) {
        self.ran = Some(runs);
    }
}

/// After `session`'s task was set to `level`: its next message starts it
/// again when its launch would differ. A task's coordinator never is: it
/// runs no commands, and its stop would end its parts. An ended session
/// starts anew on its next resume anyway.
pub(super) fn after_level(host: &AgentHost, level: AccessLevel) {
    let core = host.sessions.core();
    let _ = host.sessions.find(&host.session, |s| {
        let (Some(was), Some(launch)) = (s.relaunch().ran, s.launch()) else {
            return;
        };
        let info = s.info();
        if info.status.is_ended() || launch.tools == Some(ToolRole::Coordinator) {
            return;
        }
        let now = runs_as(
            core.as_ref(),
            info.agent,
            info.terminal,
            info.mode,
            launch.tools,
            Some(level),
        );
        s.relaunch().waits = now != was;
    });
}

/// Takes `parts`, the next message to `session`, when it is to start again
/// with them: its turn has ended and its level waits for a new launch.
/// The stop then starts it ([`on_status`]).
pub(super) fn take(ctx: &Ctx<'_>, session: &SessionId, parts: &Parts) -> bool {
    let taken = ctx.sessions.find(session, |s| {
        let idle = *s.status() == AgentStatus::Idle && !s.stopping();
        let relaunch = s.relaunch();
        if !(idle && relaunch.waits) {
            return false;
        }
        relaunch.waits = false;
        let mut with = vec![(NOTE.to_owned(), MessageFrom::Ovra)];
        with.extend(parts.iter().cloned());
        relaunch.with = Some(with);
        true
    });
    if taken.unwrap_or(false) && super::requests::stop(ctx, session.clone()).is_ok() {
        return true;
    }
    let _ = ctx.sessions.find(session, |s| s.relaunch().with = None);
    false
}

/// On the end of `host`'s session: true when a relaunch took it, so what
/// a stop sets off waits for the new run.
pub(super) fn on_status(host: &AgentHost) -> bool {
    let with = host.sessions.find(&host.session, |s| {
        let status = s.status().clone();
        let relaunch = s.relaunch();
        relaunch.waits = false;
        // Only a stop starts it again: a failed run waits for the person.
        relaunch
            .with
            .take()
            .filter(|_| status == AgentStatus::Stopped)
    });
    match with.ok().flatten() {
        Some(parts) => {
            resume(host.session.clone(), parts, host.sessions.core());
            true
        }
        None => false,
    }
}

fn resume(session: SessionId, parts: Parts, core: Option<crate::Core>) {
    let (Some(core), Ok(runtime)) = (core, tokio::runtime::Handle::try_current()) else {
        return;
    };
    runtime.spawn(async move {
        let ctx = core.agents_ctx();
        if super::requests::resume(&ctx, session.clone(), parts)
            .await
            .is_err()
        {
            // It could not start again: its task hears it stopped, as
            // after any stop.
            crate::orchestration::relaunch_failed(&core, &session);
        }
    });
}
