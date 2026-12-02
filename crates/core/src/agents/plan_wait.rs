//! A turn that hit the plan's usage limit: Ovra continues the session by
//! itself once the limit resets (`SessionInfo::plan_wait_ms`), unless the
//! person cancels it, sends a message or stops the session first.

use std::time::Duration;

use crate::Core;
use crate::core::WeakCore;
use crate::protocol::agents::{AgentMessage, AgentStatus, AgentsEvent, MessageFrom, SessionId};

use super::requests::Ctx;
use super::{AgentHost, SessionView, now_ms};

/// Waited past the reset time, so the account's limit has surely reset.
pub(crate) const MARGIN_MS: u64 = 60_000;

/// What Ovra tells the agent when it continues.
pub(crate) const NOTE: &str = "Ovra: the plan's usage limit has reset. Go on with the task from \
                               where you stopped.";

impl SessionView<'_> {
    /// Sets when Ovra continues it; `true` when that changed.
    fn set_plan_wait(&mut self, until: Option<u64>) -> bool {
        let info = &mut self.session.info;
        if info.plan_wait_ms == until {
            return false;
        }
        info.plan_wait_ms = until;
        // Kept, so that a session still waiting when Ovra quits is offered
        // to continue after it starts again.
        self.save();
        true
    }
}

impl AgentHost {
    /// The turn hit the plan's limit, which resets at `resets_at_ms`: the
    /// session continues by itself a little after that.
    pub(super) fn plan_limit(&self, resets_at_ms: u64) {
        let until = resets_at_ms.saturating_add(MARGIN_MS);
        if self
            .sessions
            .find(&self.session, |s| {
                !s.stopping() && !s.status().is_ended() && s.set_plan_wait(Some(until))
            })
            .unwrap_or(false)
        {
            self.tell_plan_wait(Some(until));
            if let Some(core) = self.sessions.core() {
                spawn(&core, self.session.clone(), until);
            }
        }
    }

    /// Nothing waits for the limit any more: a turn started, or the
    /// session ended.
    pub(super) fn clear_plan_wait(&self) {
        if self.sessions.find(&self.session, |s| s.set_plan_wait(None)) == Ok(true) {
            self.tell_plan_wait(None);
        }
    }

    fn tell_plan_wait(&self, until_ms: Option<u64>) {
        self.sink.emit(AgentsEvent::PlanWait {
            session: self.session.clone(),
            until_ms,
        });
        if let Some(core) = self.sessions.core() {
            crate::orchestration::on_plan_wait(&core, &self.session);
        }
    }
}

/// `agents.cancel_plan_wait`.
pub(super) fn cancel(
    ctx: &Ctx<'_>,
    session: &SessionId,
) -> Result<(), crate::protocol::ProtocolError> {
    let project = ctx.sessions.find(session, |s| s.info().project)?;
    AgentHost::new(
        session.clone(),
        project,
        ctx.sessions.clone(),
        ctx.sink.clone(),
    )
    .clear_plan_wait();
    Ok(())
}

fn spawn(core: &Core, session: SessionId, until: u64) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let core = core.downgrade();
    runtime.spawn(async move {
        let wait = until.saturating_sub(now_ms());
        tokio::time::sleep(Duration::from_millis(wait)).await;
        fire(core, &session, until);
    });
}

/// The limit reset: continues the session if it still waits for it.
fn fire(core: WeakCore, session: &SessionId, until: u64) {
    let Some(core) = core.upgrade() else {
        return;
    };
    let ctx = core.agents_ctx();
    let due = ctx.sessions.find(session, |s| {
        let due = s.session.info.plan_wait_ms == Some(until)
            && !s.stopping()
            && *s.status() == AgentStatus::Idle;
        // Cleared under the same lock, so a cancel meanwhile cannot race it.
        (due && s.set_plan_wait(None), s.info().project)
    });
    let Ok((true, project)) = due else {
        return;
    };
    let host = AgentHost::new(
        session.clone(),
        project,
        ctx.sessions.clone(),
        ctx.sink.clone(),
    );
    host.tell_plan_wait(None);
    let parts = vec![(NOTE.to_owned(), MessageFrom::Ovra)];
    if let Err(err) = super::requests::send(&ctx, session.clone(), parts) {
        host.message(AgentMessage::Error {
            message: format!(
                "Ovra could not continue after the plan's limit reset: {}",
                err.message
            ),
        });
    }
}
