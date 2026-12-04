//! Work an agent leaves running in the background: a command it started
//! with `run_in_background`, a subagent working on its own. The task is not
//! done while any of it runs: a turn that ends meanwhile sets nothing off
//! (no report to the coordinator, no review), and the agent goes on by
//! itself once the work ends. If it does not within [`SETTLE`], Ovra lets
//! the ended turn count after all.
//!
//! That work dies with the agent's process. When the process ends or Ovra
//! quits while some runs, and the person did not stop the session, the
//! agent hears at its next run which work was cut ([`cut_note`]); a session
//! whose process ended under a running Ovra goes on right away.

use std::time::Duration;

use super::requests::Ctx;
use super::{AgentHost, SessionView, now_ms};
use crate::protocol::agents::{
    AgentStatus, AgentsEvent, BackgroundJob, BackgroundOutput, MessageFrom, SessionId,
};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::BackgroundTask;

type Result<T> = std::result::Result<T, ProtocolError>;

/// How long Ovra waits, once the last background work ended, for the agent
/// to go on by itself before the turn that ended counts as finished.
pub(crate) const SETTLE: Duration = Duration::from_secs(5);

/// Background work a session's last process took with it.
#[derive(Debug, Default)]
pub(super) struct Cut {
    /// Each job's description, for the agent's next run.
    jobs: Vec<String>,
    /// This run went on right away after a cut: another cut before the
    /// person's next message waits for the next run, so a process that
    /// keeps dying is not started over and over (its own turns, or Ovra's
    /// notes, do not count).
    resumed: bool,
}

impl Cut {
    /// The process ended (not by the person's stop) with `background`.
    pub(super) fn ended(&mut self, background: Vec<BackgroundJob>) {
        self.jobs
            .extend(background.into_iter().map(|job| job.description));
    }

    /// Ovra quit while `background` ran: the work is cut; whether there was any.
    pub(super) fn quit(&mut self, background: &mut Vec<BackgroundJob>) -> bool {
        self.ended(std::mem::take(background));
        !self.jobs.is_empty()
    }

    /// The person wrote to the session: a cut may go on right away again.
    pub(super) fn person_spoke(&mut self) {
        self.resumed = false;
    }
}

/// What the agent is told at its next run about the background work its
/// last process took with it. The first line is the one the person reads.
pub(crate) fn cut_note(jobs: &[String]) -> String {
    let mut note = String::from(
        "A restart of your agent process cut the work you left running in the background.\n",
    );
    for job in jobs {
        note.push_str(&format!("- {job}\n"));
    }
    note.push_str(
        "It did not finish and its output is gone. Run it again, then go on with the task.",
    );
    note
}

impl SessionView<'_> {
    /// Not idle: a turn runs or waits to, or background work runs.
    pub(crate) fn busy(&self) -> bool {
        self.session.busy()
    }

    /// Whether a long run Ovra owns for it runs, ended or not.
    pub(crate) fn has_long_runs(&self) -> bool {
        !self.session.long_runs.is_empty()
    }

    /// Whether the turn that just ended waits for background work: called
    /// as the session moves to a new status.
    pub(super) fn defer_idle(&mut self) -> bool {
        let defer = self.session.info.status == AgentStatus::Idle
            && !self.session.info.background.is_empty();
        self.session.idle_deferred = defer;
        defer
    }

    /// Replaces the runtime's part of the list with `tasks`, each keeping
    /// when it was first seen; Ovra's long runs follow them. The new list
    /// if it changed, and whether a turn waited for the work that is now
    /// all gone.
    fn set_background(
        &mut self,
        tasks: Vec<BackgroundTask>,
        now: u64,
    ) -> Option<(Vec<BackgroundJob>, bool)> {
        let info = &mut self.session.info;
        // An ended session's agent runs nothing; Ovra's runs go on.
        let tasks = if info.status.is_ended() {
            Vec::new()
        } else {
            tasks
        };
        let mut jobs: Vec<BackgroundJob> = tasks
            .into_iter()
            .map(|t| BackgroundJob {
                started_ms: info
                    .background
                    .iter()
                    .find(|j| j.id == t.id)
                    .map_or(now, |j| j.started_ms),
                id: t.id,
                description: t.description,
                kind: t.kind,
            })
            .collect();
        jobs.extend(self.session.long_runs.iter().cloned());
        if jobs == info.background {
            return None;
        }
        info.background.clone_from(&jobs);
        let settle = jobs.is_empty() && self.session.idle_deferred;
        // Kept, so the next run of Ovra knows what its quit cut.
        self.save();
        Some((jobs, settle))
    }

    /// The list again after Ovra's long runs changed; `gone`: the run that
    /// just ended.
    pub(super) fn refresh_background(
        &mut self,
        gone: Option<&str>,
    ) -> Option<(Vec<BackgroundJob>, bool)> {
        let tasks = self
            .session
            .info
            .background
            .iter()
            .filter(|j| Some(j.id.as_str()) != gone)
            .filter(|j| !self.session.long_runs.iter().any(|l| l.id == j.id))
            .map(|j| BackgroundTask {
                id: j.id.clone(),
                description: j.description.clone(),
                kind: j.kind,
            })
            .collect();
        self.set_background(tasks, now_ms())
    }

    /// The process ended: what it ran in the background ends with it, but
    /// Ovra's long runs go on. `cut`: not by the person's stop.
    pub(super) fn process_ended(&mut self, cut: bool) {
        let session = &mut *self.session;
        let background = std::mem::replace(&mut session.info.background, session.long_runs.clone());
        if cut {
            let own = background
                .into_iter()
                .filter(|j| !session.long_runs.iter().any(|l| l.id == j.id))
                .collect();
            session.cut.ended(own);
        }
    }

    /// The note about cut work for this run's first message, once.
    pub(super) fn take_cut(&mut self) -> Option<String> {
        let jobs = std::mem::take(&mut self.session.cut.jobs);
        (!jobs.is_empty()).then(|| cut_note(&jobs))
    }

    /// The cut jobs, if the session that just ended goes on right away
    /// with them: one whose agent can resume, not resumed for a cut since
    /// the person last wrote to it.
    pub(super) fn resume_cut(&mut self) -> Option<Vec<String>> {
        let session = &mut *self.session;
        let resume = session.info.status.is_ended()
            && !session.cut.jobs.is_empty()
            && !session.cut.resumed
            && session.agent_session.is_some();
        if !resume {
            return None;
        }
        session.cut.resumed = true;
        Some(std::mem::take(&mut session.cut.jobs))
    }

    /// Takes the deferred end of a turn if nothing came after it.
    fn take_deferred(&mut self) -> bool {
        let take = self.session.idle_deferred
            && self.session.info.status == AgentStatus::Idle
            && self.session.info.background.is_empty();
        if take {
            self.session.idle_deferred = false;
        }
        take
    }
}

impl AgentHost {
    /// What the session runs in the background now, all of it: the runtime
    /// reports the whole list on each change.
    pub fn background(&self, tasks: Vec<BackgroundTask>) {
        let changed = self
            .sessions
            .find(&self.session, |s| s.set_background(tasks, now_ms()));
        if let Ok(Some(changed)) = changed {
            self.background_changed(changed);
        }
    }

    /// Tells clients the session's new background list; a turn that
    /// waited for the work that is all gone counts after a moment.
    pub(super) fn background_changed(&self, (jobs, settle): (Vec<BackgroundJob>, bool)) {
        self.sink.emit(AgentsEvent::Background {
            session: self.session.clone(),
            jobs,
        });
        if let Some(core) = self.sessions.core() {
            crate::power::sessions_changed(&core);
        }
        if settle {
            self.settle_later();
        }
    }

    /// After [`SETTLE`], lets the turn that waited for background work
    /// count as finished, unless the agent went on meanwhile.
    fn settle_later(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let host = self.clone();
        runtime.spawn(async move {
            tokio::time::sleep(SETTLE).await;
            let taken = host
                .sessions
                .find(&host.session, |s| s.take_deferred())
                .unwrap_or(false);
            if taken && let Some(core) = host.sessions.core() {
                crate::orchestration::on_status(&core, &host.session, &AgentStatus::Idle);
            }
        });
    }
}

/// Resumes `session`, whose process ended with `jobs` running, with the
/// note about them; if it cannot go on now, its next run tells the agent.
pub(super) fn resume_cut(core: crate::Core, session: SessionId, jobs: Vec<String>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        keep_cut(&core, &session, jobs);
        return;
    };
    runtime.spawn(async move {
        let parts = vec![(cut_note(&jobs), MessageFrom::Ovra)];
        let resumed = super::requests::resume(&core.agents_ctx(), session.clone(), parts).await;
        if resumed.is_err() {
            keep_cut(&core, &session, jobs);
        }
    });
}

/// Keeps `jobs` for the session's next run.
fn keep_cut(core: &crate::Core, session: &SessionId, jobs: Vec<String>) {
    let _ = core.sessions().find(session, |s| {
        s.session.cut.jobs.splice(0..0, jobs);
    });
}

fn running(
    ctx: &Ctx<'_>,
    session: &SessionId,
) -> Result<std::sync::Arc<dyn crate::services::RunningAgent>> {
    ctx.sessions
        .find(session, |s| {
            s.process()
                .filter(|_| !s.stopping() && !s.status().is_ended())
        })?
        .ok_or_else(|| ProtocolError::new(ErrorCode::Conflict, "the task is not running"))
}

/// `agents.background_output`.
pub(super) async fn output(
    ctx: &Ctx<'_>,
    session: &SessionId,
    job: &str,
) -> Result<BackgroundOutput> {
    let core = ctx.sessions.core();
    if let Some(output) = core.and_then(|c| super::long_runs::output(&c, session, job)) {
        return output;
    }
    running(ctx, session)?.background_output(job).await
}

/// `agents.stop_background`.
pub(super) fn stop(ctx: &Ctx<'_>, session: &SessionId, job: &str) -> Result<()> {
    let core = ctx.sessions.core();
    if core.is_some_and(|c| super::long_runs::stop(&c, session, job)) {
        return Ok(());
    }
    running(ctx, session)?.stop_background(job)
}
