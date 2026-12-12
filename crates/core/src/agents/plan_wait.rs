//! A turn that hit the plan's usage limit: Ovra continues the session by
//! itself once the limit resets (`SessionInfo::plan_wait_ms`), unless the
//! person cancels it, sends a message or stops the session first. A turn
//! that ended in a passing failure of the service (busy, timed out, cut
//! off) waits the same way, a little longer each time, and is tried again
//! (`SessionInfo::wait_retry`).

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

/// What Ovra tells the agent when it tries a failed turn again.
pub(crate) const RETRY_NOTE: &str = "Ovra: your last turn ended in a passing error of the \
                                     service. Go on with the task from where it stopped.";

/// How long a turn that failed in passing waits before each try, in a row;
/// after the last the person decides.
pub(crate) const RETRY_AFTER_MS: [u64; 3] = [60_000, 240_000, 900_000];

/// Words of a failure that may pass by itself: an overloaded or failing
/// API, or the network.
const TRANSIENT: [&str; 11] = [
    "overloaded",
    "request timed out",
    "connection error",
    "api error: 500",
    "api error: 502",
    "api error: 503",
    "api error: 504",
    "api error: 529",
    "internal server error",
    "econnreset",
    "etimedout",
];

/// Words that keep a failure from being tried again even when it also
/// names a passing error: the person must act (sign in, limits, billing,
/// access).
const NEEDS_PERSON: [&str; 9] = [
    "limit",
    "login",
    "log in",
    "sign in",
    "auth",
    "credit",
    "billing",
    "denied",
    "permission",
];

/// Whether an error's first line names a failure that may pass by itself.
pub(crate) fn passing_failure(line: &str) -> bool {
    !needs_person(line) && TRANSIENT.iter().any(|w| line.to_lowercase().contains(w))
}

/// Whether an error's first line names something only the person can fix
/// (sign in, limits, billing, access).
pub(crate) fn needs_person(line: &str) -> bool {
    let line = line.to_lowercase();
    NEEDS_PERSON.iter().any(|w| line.contains(w))
}

impl SessionView<'_> {
    /// Sets when Ovra continues it, and whether that tries a failed turn
    /// again; `true` when that changed.
    fn set_plan_wait(&mut self, until: Option<u64>, retry: bool) -> bool {
        let info = &mut self.session.info;
        let retry = retry && until.is_some();
        if info.plan_wait_ms == until && info.wait_retry == retry {
            return false;
        }
        info.plan_wait_ms = until;
        info.wait_retry = retry;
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
                !s.stopping() && !s.status().is_ended() && s.set_plan_wait(Some(until), false)
            })
            .unwrap_or(false)
        {
            self.tell_plan_wait(Some(until), false);
            if let Some(core) = self.sessions.core() {
                spawn(&core, self.session.clone(), until);
            }
        }
    }

    /// The turn ended in a passing failure: the session tries again a
    /// little later, unless it tried as often as it may in a row.
    pub(super) fn retry_later(&self) {
        let until = self
            .sessions
            .find(&self.session, |s| {
                if s.stopping() || s.status().is_ended() {
                    return None;
                }
                let tried = usize::from(s.session.error_retries);
                let wait = RETRY_AFTER_MS.get(tried)?;
                let until = now_ms().saturating_add(*wait);
                s.session.error_retries = s.session.error_retries.saturating_add(1);
                s.set_plan_wait(Some(until), true).then_some(until)
            })
            .ok()
            .flatten();
        if let Some(until) = until {
            self.tell_plan_wait(Some(until), true);
            if let Some(core) = self.sessions.core() {
                spawn(&core, self.session.clone(), until);
            }
        }
    }

    /// Notes whether the current turn reported an error; a turn that ends
    /// without one starts the count of tries in a row over.
    pub(super) fn turn_error(&self, message: &AgentMessage) {
        let _ = self.sessions.find(&self.session, |s| {
            if matches!(
                message,
                AgentMessage::Error { .. } | AgentMessage::PlanLimit { .. }
            ) {
                s.session.turn_error = true;
            } else if matches!(message, AgentMessage::TurnEnd { .. })
                && !std::mem::take(&mut s.session.turn_error)
            {
                s.session.error_retries = 0;
            }
        });
    }

    /// Nothing waits for the limit any more: a turn started, or the
    /// session ended.
    pub(super) fn clear_plan_wait(&self) {
        if self
            .sessions
            .find(&self.session, |s| s.set_plan_wait(None, false))
            == Ok(true)
        {
            self.tell_plan_wait(None, false);
        }
    }

    fn tell_plan_wait(&self, until_ms: Option<u64>, retry: bool) {
        self.sink.emit(AgentsEvent::PlanWait {
            session: self.session.clone(),
            until_ms,
            retry,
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
        let retry = s.session.info.wait_retry;
        // Cleared under the same lock, so a cancel meanwhile cannot race it.
        (due && s.set_plan_wait(None, false), retry, s.info().project)
    });
    let Ok((true, retry, project)) = due else {
        return;
    };
    let host = AgentHost::new(
        session.clone(),
        project,
        ctx.sessions.clone(),
        ctx.sink.clone(),
    );
    host.tell_plan_wait(None, false);
    let note = if retry { RETRY_NOTE } else { NOTE };
    let parts = vec![(note.to_owned(), MessageFrom::Ovra)];
    if let Err(err) = super::requests::send(&ctx, session.clone(), parts) {
        let after = if retry {
            "to try the failed turn again"
        } else {
            "after the plan's limit reset"
        };
        host.message(AgentMessage::Error {
            message: format!("Ovra could not continue {after}: {}", err.message),
        });
    }
}
