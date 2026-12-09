//! An agent that waited a long time for its next message gives its
//! process back (`docs/specs/agent-sleep.md`). Each idle `claude` process
//! holds ~110 MB, and a person may keep many finished tasks around. After
//! [`AFTER_MS`] its prompt cache has long expired, so starting it again in
//! its own conversation costs the same tokens as its next message would
//! have; the next message only waits a little longer for the start.
//!
//! Nobody else sees the sleep: the session stays idle, its task sees no
//! stop, its parts go on, and its next message (the person's, its lead's,
//! news on its board) starts it again with that message.

use std::sync::Arc;

use super::requests::{Ctx, Parts, conflict};
use super::{AgentHost, SessionView, Sessions};
use crate::Core;
use crate::orchestration::Written;
use crate::protocol::ProtocolError;
use crate::protocol::agents::{AgentKind, AgentStatus, SessionId};
use crate::services::{AgentImage, RunningAgent};

/// How long a session waits idle before its process ends: past Claude's
/// longest prompt cache (one hour), so the start costs no extra tokens.
pub(crate) const AFTER_MS: u64 = 60 * 60 * 1000;

/// A session's process while it waits for its next message.
#[derive(Debug, Default)]
pub(super) enum Sleep {
    /// It has its process, or it is not idle.
    #[default]
    Awake,
    /// Its process was asked to end; `with`: what came for it meanwhile.
    Falling { with: Option<Waking> },
    /// Idle without a process: its next message starts one.
    Asleep,
    /// Its process is starting again: messages wait in its queue.
    Waking,
}

/// The messages that start it again.
#[derive(Debug)]
pub(super) struct Waking {
    parts: Parts,
    images: Vec<AgentImage>,
    written: Written,
}

/// Puts to sleep every session that waited long enough by `now`.
pub(crate) fn tick(core: &Core, now: u64) {
    let sessions = core.sessions();
    for id in sessions.drowsy(now) {
        if holds_more(core, &id) {
            continue;
        }
        let process = sessions.find(&id, |s| s.fall_asleep(now));
        if let Ok(Some(process)) = process {
            tracing::info!(session = %id.0, "an idle agent gives its process back");
            process.stop();
        }
    }
}

/// Its process holds what ends with it besides the conversation: a
/// browser, terminals, a debugger.
fn holds_more(core: &Core, session: &SessionId) -> bool {
    core.browser_state().has_pages(session)
        || super::term_tools::has_terminals(core, session)
        || super::debug::debugs(core, session)
}

impl Sessions {
    /// Sessions that may sleep at `now`.
    fn drowsy(&self, now: u64) -> Vec<SessionId> {
        let list = super::lock(&self.list);
        list.iter()
            .filter(|s| may_sleep(s, now) && !self.permissions.has_pending(&s.info.id))
            .map(|s| s.info.id.clone())
            .collect()
    }
}

fn may_sleep(s: &super::Session, now: u64) -> bool {
    matches!(s.sleep, Sleep::Awake)
        && s.info.status == AgentStatus::Idle
        && !s.stopping
        && s.process.is_some()
        && s.agent_session.is_some()
        && s.launch.is_some()
        && s.info.agent == AgentKind::Claude
        && !s.info.terminal
        && s.info.background.is_empty()
        && s.long_runs.is_empty()
        && s.queued.is_none()
        && s.later.is_empty()
        && s.aside.is_none()
        && !s.idle_deferred
        && s.info.plan_wait_ms.is_none()
        && !s.relaunch.under_way()
        && s.info
            .status_since_ms
            .is_some_and(|since| since + AFTER_MS <= now)
}

impl SessionView<'_> {
    /// Takes its process to end it, when it still may sleep.
    fn fall_asleep(&mut self, now: u64) -> Option<Arc<dyn RunningAgent>> {
        if !may_sleep(self.session, now) || self.permissions.has_pending(&self.session.info.id) {
            return None;
        }
        self.session.sleep = Sleep::Falling { with: None };
        self.session.pid = None;
        self.session.process.take()
    }

    /// Whether it sleeps or is falling asleep or waking: no process, and
    /// still idle to everyone.
    pub(super) fn sleeps(&self) -> bool {
        !matches!(self.session.sleep, Sleep::Awake)
    }

    /// Wakes it: a stop and a new process are the person's again.
    pub(super) fn awake(&mut self) {
        self.session.sleep = Sleep::Awake;
    }
}

/// The end of `host`'s process as it falls asleep: none of what an end
/// sets off, and it starts again at once if a message came meanwhile.
/// True when the end was the sleep's.
pub(super) fn ended(host: &AgentHost) -> bool {
    let fell = host.sessions.find(&host.session, |s| {
        let Sleep::Falling { with } = &mut s.session.sleep else {
            return None;
        };
        if s.session.stopping {
            return None;
        }
        let with = with.take();
        s.session.process = None;
        s.session.pid = None;
        s.session.sleep = if with.is_some() {
            Sleep::Waking
        } else {
            Sleep::Asleep
        };
        Some((with, s.run()))
    });
    let Ok(Some((with, run))) = fell else {
        return false;
    };
    host.sessions.net_stop(&host.session);
    if let Some(core) = host.sessions.core() {
        // Its proxy ended: grants on it with it. Its servers stay.
        crate::servers::session_ended(&core, &host.session, run);
        if let Some(with) = with {
            spawn_wake(core, host.session.clone(), with);
        }
    }
    true
}

/// `parts` for `session`, which has no process: a sleeping session starts
/// again with them. `None` when it does not sleep.
pub(super) fn send(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: Parts,
    images: Vec<AgentImage>,
    written: Written,
) -> Option<Result<(), ProtocolError>> {
    let only_board = parts.is_empty();
    // News on its board wakes it only when the board has something.
    let empty_board = only_board
        && super::requests::with_board(ctx, session, Vec::new())
            .1
            .is_none();
    let woken = ctx.sessions.find(session, |s| {
        let idle = s.session.info.status == AgentStatus::Idle;
        if s.session.stopping || s.session.info.status.is_ended() {
            return None;
        }
        let waking = Waking {
            parts,
            images,
            written,
        };
        Some(match &mut s.session.sleep {
            Sleep::Awake => return None,
            // Asleep or falling asleep while a turn runs: it never does.
            Sleep::Asleep | Sleep::Falling { .. } if !idle => return None,
            Sleep::Asleep if empty_board => Ok(None),
            Sleep::Asleep => {
                s.session.sleep = Sleep::Waking;
                Ok(Some(waking))
            }
            Sleep::Falling { with: Some(with) } => {
                with.parts.extend(waking.parts);
                with.images.extend(waking.images);
                Ok(None)
            }
            Sleep::Falling { with } => {
                *with = Some(waking);
                Ok(None)
            }
            // Its new run takes its board; words wait for its first turn.
            Sleep::Waking if only_board => Ok(None),
            Sleep::Waking => s
                .keep(waking.parts, waking.images, waking.written, false)
                .map(|_| None),
        })
    });
    let woken = match woken {
        Ok(Some(woken)) => woken,
        Ok(None) => return None,
        Err(err) => return Some(Err(err)),
    };
    let waking = match woken {
        Ok(Some(waking)) => waking,
        Ok(None) => {
            super::queue::changed(ctx, session);
            return Some(Ok(()));
        }
        Err(err) => return Some(Err(err)),
    };
    let Some(core) = ctx.sessions.core() else {
        let _ = ctx
            .sessions
            .find(session, |s| s.session.sleep = Sleep::Asleep);
        return Some(Err(conflict("Ovra is shutting down")));
    };
    spawn_wake(core, session.clone(), waking);
    Some(Ok(()))
}

/// Starts `session`'s agent again in its own conversation with `waking`.
fn spawn_wake(core: Core, session: SessionId, waking: Waking) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        let _ = core
            .sessions()
            .find(&session, |s| s.session.sleep = Sleep::Asleep);
        return;
    };
    runtime.spawn(async move {
        let ctx = core.agents_ctx();
        let Waking {
            parts,
            images,
            written,
        } = waking;
        let words = parts.clone();
        let started = super::requests::wake_as(&ctx, session.clone(), parts, images).await;
        let _ = ctx.sessions.find(&session, |s| s.awake());
        if let Err(err) = started {
            failed(&ctx, &session, words, written, err);
        }
    });
}

/// It could not start again: it says why, as a run that fails does, and
/// its words wait for the person's Continue.
fn failed(ctx: &Ctx<'_>, session: &SessionId, words: Parts, written: Written, err: ProtocolError) {
    let Ok((project, idle)) = ctx.sessions.find(session, |s| {
        (s.info().project, *s.status() == AgentStatus::Idle)
    }) else {
        return;
    };
    let host = AgentHost::new(
        session.clone(),
        project,
        ctx.sessions.clone(),
        ctx.sink.clone(),
    );
    // A run that failed after its start already said so.
    if idle {
        host.status(AgentStatus::Failed {
            message: err.message,
        });
    }
    if !words.is_empty()
        && ctx
            .sessions
            .find(session, |s| {
                s.keep(words, Vec::new(), written, true).is_ok()
            })
            .unwrap_or(false)
    {
        super::queue::changed(ctx, session);
    }
}

#[cfg(test)]
mod tests;
