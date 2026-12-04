//! Work an agent leaves running in the background: a command it started
//! with `run_in_background`, a subagent working on its own. The task is not
//! done while any of it runs: a turn that ends meanwhile sets nothing off
//! (no report to the coordinator, no review), and the agent goes on by
//! itself once the work ends. If it does not within [`SETTLE`], Ovra lets
//! the ended turn count after all.

use std::time::Duration;

use super::requests::Ctx;
use super::{AgentHost, SessionView, now_ms};
use crate::protocol::agents::{
    AgentStatus, AgentsEvent, BackgroundJob, BackgroundOutput, SessionId,
};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::BackgroundTask;

type Result<T> = std::result::Result<T, ProtocolError>;

/// How long Ovra waits, once the last background work ended, for the agent
/// to go on by itself before the turn that ended counts as finished.
pub(crate) const SETTLE: Duration = Duration::from_secs(5);

impl SessionView<'_> {
    /// Not idle: a turn runs or waits to, or background work runs.
    pub(crate) fn busy(&self) -> bool {
        self.session.busy()
    }

    /// Whether the turn that just ended waits for background work: called
    /// as the session moves to a new status.
    pub(super) fn defer_idle(&mut self) -> bool {
        let defer = self.session.info.status == AgentStatus::Idle
            && !self.session.info.background.is_empty();
        self.session.idle_deferred = defer;
        defer
    }

    /// Replaces the list with `tasks`, each keeping when it was first seen.
    /// The new list if it changed, and whether a turn waited for the work
    /// that is now all gone.
    fn set_background(
        &mut self,
        tasks: Vec<BackgroundTask>,
        now: u64,
    ) -> Option<(Vec<BackgroundJob>, bool)> {
        let info = &mut self.session.info;
        if info.status.is_ended() {
            return None;
        }
        let jobs: Vec<BackgroundJob> = tasks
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
        if jobs == info.background {
            return None;
        }
        info.background.clone_from(&jobs);
        let settle = jobs.is_empty() && self.session.idle_deferred;
        Some((jobs, settle))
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
        let Ok(Some((jobs, settle))) = changed else {
            return;
        };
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
    running(ctx, session)?.background_output(job).await
}

/// `agents.stop_background`.
pub(super) fn stop(ctx: &Ctx<'_>, session: &SessionId, job: &str) -> Result<()> {
    running(ctx, session)?.stop_background(job)
}
