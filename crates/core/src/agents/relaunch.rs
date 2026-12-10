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
use crate::orchestration::Written;
use crate::protocol::ProtocolError;
use crate::protocol::agents::{AgentMessage, AgentStatus, MessageFrom, SessionId};
use crate::protocol::policy::AccessLevel;
use crate::services::{AgentImage, ToolRole};

/// What the agent reads as it starts again.
pub(crate) const NOTE: &str = "Ovra started you again so that your new access applies.\n\
     Your task's access level changed while you worked. If something was refused or blocked \
     before, try it again now. Commands and terminals you left running in the background \
     were stopped. If you had finished, say so in one line.";

/// What the agent reads as a go-back's new run starts without the
/// person's words (`docs/specs/rewind.md`).
const AGAIN: &str = "Ovra started you again.";

/// A session's launch for a new access level.
#[derive(Debug, Default)]
pub(crate) struct Relaunch {
    /// Waits for the next message.
    waits: bool,
    /// A go-back set the conversation back (`docs/specs/rewind.md`): the
    /// next message starts the agent again, which continues from there.
    rewind: bool,
    /// Stopped to start again with these words: the stop starts it.
    with: Option<Parts>,
    /// Stopped, and starting again.
    resuming: bool,
    /// How this run was launched.
    ran: Option<RunsAs>,
    /// Its board got news while its turn ran: the turn's end starts it
    /// again, and the new run takes what waits on the board.
    woken: bool,
}

impl Relaunch {
    /// From the stop until the new run has started: messages wait.
    pub(crate) fn under_way(&self) -> bool {
        self.with.is_some() || self.resuming
    }
    /// This run was launched as the person, outside the sandbox.
    pub(super) fn ran_outside(&self) -> bool {
        self.ran.as_ref().is_some_and(|r| r.outside_sandbox)
    }
    /// This run was launched `as`.
    pub(super) fn ran(&mut self, runs: RunsAs) {
        self.ran = Some(runs);
    }
    /// Starts again with `with` at its next end, as a taken message does.
    #[cfg(test)]
    pub(crate) fn set_with(&mut self, with: Parts) {
        self.with = Some(with);
    }
    /// Whether a new level waited for another launch; it waits no more.
    pub(super) fn take_waits(&mut self) -> bool {
        std::mem::take(&mut self.waits)
    }
    /// The new run started: what comes now is its own.
    pub(super) fn started(&mut self) {
        self.resuming = false;
        self.rewind = false;
    }
    /// After a go-back that set the conversation back (true), or its undo.
    pub(super) fn set_rewind(&mut self, rewind: bool) {
        self.rewind = rewind;
    }
}

/// After `session`'s task was set to `level`: its next message starts it
/// again when its launch would differ. A task's coordinator never is: its
/// stop would end its parts; one that acts stops acting at once below Auto
/// (`AgentHost::outside_coordinator`). An ended session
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
            Some(level),
        );
        s.relaunch().waits = now != was;
    });
}

/// A message to `session` while it starts again: it waits for the new run
/// (true), as a message queued behind a turn does. A wake with no words
/// (`parts` empty: its board has news) needs nothing: the new run takes
/// what waits on its board.
pub(super) fn keeps(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: &Parts,
    images: &[AgentImage],
    written: Written,
) -> Result<bool, ProtocolError> {
    let kept = ctx.sessions.find(session, |s| {
        if !s.relaunching() {
            return Ok(false);
        }
        if parts.is_empty() {
            return Ok(true);
        }
        s.keep(parts.clone(), images.to_vec(), written, false)
            .map(|_| true)
    })??;
    if kept && !parts.is_empty() {
        super::queue::changed(ctx, session);
    }
    Ok(kept)
}

/// A message to `session` while its turn runs and its new level waits for
/// another launch: it waits for the turn's end, which then starts the
/// agent again with it (true). Sent into the running turn instead, the
/// old launch would take it: a worker told "Applied: Full access" tried
/// again in its old sandbox and failed (transcript review 2026-12-08).
/// A wake with no words (its board has news, such as an answer passed on
/// from the person's card) leaves the news on the board for the new run.
pub(super) fn holds(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: &Parts,
    images: &[AgentImage],
    written: Written,
) -> Result<bool, ProtocolError> {
    let held = ctx.sessions.find(session, |s| {
        let busy = !matches!(s.status(), AgentStatus::Idle) && !s.status().is_ended();
        if !(busy && s.relaunch().waits && !s.stopping()) {
            return Ok(false);
        }
        if parts.is_empty() {
            s.relaunch().woken = true;
            return Ok(true);
        }
        s.keep(parts.clone(), images.to_vec(), written, false)
            .map(|_| true)
    })??;
    if held && !parts.is_empty() {
        super::queue::changed(ctx, session);
    }
    Ok(held)
}

/// `host`'s turn ended after its board got news it held ([`holds`]):
/// a wake starts it again, unless a queued message already did.
pub(super) fn turn_ended(host: &AgentHost) {
    let woken = host
        .sessions
        .find(&host.session, |s| std::mem::take(&mut s.relaunch().woken))
        .unwrap_or(false);
    if let (true, Some(core)) = (woken, host.sessions.core()) {
        let _ = super::requests::send(&core.agents_ctx(), host.session.clone(), Vec::new());
    }
}

/// Takes `parts`, the next message to `session`, when it is to start again
/// with them: its turn has ended and its level waits for a new launch.
/// The stop then starts it ([`on_status`]). A message with images waits
/// for the new run's first turn: only words start a run again.
pub(super) fn take(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: &Parts,
    images: &[AgentImage],
    written: Written,
) -> bool {
    // `Some(kept)`: taken, with the queued id of a message with images.
    let taken = ctx.sessions.find(session, |s| {
        let idle = *s.status() == AgentStatus::Idle && !s.stopping();
        let relaunch = s.relaunch();
        if !(idle && (relaunch.waits || relaunch.rewind)) {
            return None;
        }
        // A go-back alone needs no word of Ovra's, but a run starts only
        // with words.
        let note = if relaunch.waits {
            Some(NOTE)
        } else {
            (parts.is_empty() || !images.is_empty()).then_some(AGAIN)
        };
        let mut with: Parts = note
            .map(|n| (n.to_owned(), MessageFrom::Ovra))
            .into_iter()
            .collect();
        let mut kept = None;
        if images.is_empty() {
            with.extend(parts.iter().cloned());
        } else {
            kept = Some(s.keep(parts.clone(), images.to_vec(), written, true).ok()?);
        }
        let relaunch = s.relaunch();
        let was = (relaunch.waits, relaunch.rewind);
        relaunch.waits = false;
        relaunch.rewind = false;
        relaunch.with = Some(with);
        Some((kept, was))
    });
    let Ok(Some((kept, (waits, rewind)))) = taken else {
        return false;
    };
    if super::requests::stop(ctx, session.clone()).is_ok() {
        if kept.is_some() {
            super::queue::changed(ctx, session);
        }
        return true;
    }
    // Not stopped: it goes on as it runs, this message sent as usual, and
    // its next message tries again.
    let _ = ctx.sessions.find(session, |s| {
        if let Some(id) = kept {
            s.unqueue(id);
        }
        let relaunch = s.relaunch();
        relaunch.with = None;
        relaunch.waits = waits;
        relaunch.rewind = rewind;
    });
    false
}

/// On the end of `host`'s session: true when a relaunch took it, so what
/// a stop sets off waits for the new run.
pub(super) fn on_status(host: &AgentHost) -> bool {
    let with = host.sessions.find(&host.session, |s| {
        let stopped = *s.status() == AgentStatus::Stopped;
        let relaunch = s.relaunch();
        relaunch.waits = false;
        relaunch.rewind = false;
        relaunch.woken = false;
        let with = relaunch.with.take()?;
        if stopped {
            relaunch.resuming = true;
            return Some(Ok(with));
        }
        // The stop ended as a failure: it waits for the person, the words
        // it was to start with first in its queue for their Continue.
        Some(Err(keep_words(s, with)))
    });
    match with.ok().flatten() {
        Some(Ok(parts)) => {
            resume(host.clone(), parts);
            true
        }
        Some(Err(kept)) => {
            if kept && let Some(core) = host.sessions.core() {
                super::queue::changed(&core.agents_ctx(), &host.session);
            }
            true
        }
        None => false,
    }
}

/// Puts the words of `with` (all but Ovra's notes) first in the queue;
/// true if any were.
fn keep_words(s: &mut super::SessionView<'_>, with: Parts) -> bool {
    let words: Parts = with
        .into_iter()
        .filter(|(text, _)| text != NOTE && text != AGAIN)
        .collect();
    !words.is_empty() && s.keep(words, Vec::new(), Written::now(false), true).is_ok()
}

/// Starts `host`'s session again with `with` and what waits on its board.
fn resume(host: AgentHost, with: Parts) {
    let (Some(core), Ok(runtime)) = (host.sessions.core(), tokio::runtime::Handle::try_current())
    else {
        let _ = host
            .sessions
            .find(&host.session, |s| s.relaunch().resuming = false);
        return;
    };
    runtime.spawn(async move {
        let ctx = core.agents_ctx();
        let session = host.session.clone();
        let (parts, board) = super::requests::with_board(&ctx, &session, with.clone());
        let started = super::requests::resume_as(&ctx, session.clone(), parts, true).await;
        // Still resuming: it failed before its new run started. After that,
        // its run failed as any run does, and said so.
        let before = ctx
            .sessions
            .find(&session, |s| std::mem::take(&mut s.relaunch().resuming))
            .unwrap_or(false);
        match started {
            Ok(_) => super::requests::delivered(&ctx, &session, board),
            Err(err) if before => failed(&ctx, &host, with, &err),
            // Its new run failed: it said so, unless it failed before it
            // ran at all, which nobody else hears of.
            Err(err) => {
                let starting = ctx
                    .sessions
                    .find(&session, |s| *s.status() == AgentStatus::Starting)
                    .unwrap_or(false);
                if starting {
                    // Its words wait for the person's Continue, as when
                    // it could not start at all.
                    if ctx
                        .sessions
                        .find(&session, |s| keep_words(s, with))
                        .unwrap_or(false)
                    {
                        super::queue::changed(&ctx, &session);
                    }
                    host.status(AgentStatus::Failed {
                        message: err.message,
                    });
                }
            }
        }
    });
}

/// It could not start again: the words it was to start with wait for the
/// person's next Continue, the board's stay on the board, the transcript
/// says why, and its task hears it stopped, as after any stop.
fn failed(ctx: &Ctx<'_>, host: &AgentHost, with: Parts, err: &ProtocolError) {
    if ctx
        .sessions
        .find(&host.session, |s| keep_words(s, with))
        .unwrap_or(false)
    {
        super::queue::changed(ctx, &host.session);
    }
    host.message(AgentMessage::Error {
        message: format!(
            "Ovra stopped the agent to start it again with its new access, and could not: {} \
             Continue it to try again; messages to it wait.",
            err.message
        ),
    });
    if let Some(core) = host.sessions.core() {
        crate::orchestration::relaunch_failed(&core, &host.session);
    }
}
