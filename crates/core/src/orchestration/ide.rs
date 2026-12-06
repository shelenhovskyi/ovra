//! What Ovra's IDE tools do, for `ovra-mcp-server` (task 3.C). Every call
//! names its caller; a coordinator reaches only its own task's workers, and
//! a worker only itself.

use super::{Result, forbidden, not_found, review, tasks};
use crate::Core;
use crate::agents;
use crate::path::RelPath;
use crate::protocol::agents::{AgentMessage, AgentStatus, MessageFrom, SessionId, SessionMode};
use crate::protocol::board::EntryId;
use crate::protocol::levels::Level;
use crate::protocol::orchestration::{OrchestrationEvent, ShowTarget, Step, StepState, Worker};
use crate::protocol::review::{ReviewId, ReviewItem, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{ToolCaller, ToolRole};

/// Most messages one `read_output` call returns.
const MAX_OUTPUT_MESSAGES: usize = 200;

/// Most steps of a task's plan.
const MAX_STEPS: usize = 8;

/// The longest step, in characters.
const MAX_STEP: usize = 120;

/// What a lead picked for a new part: its level and why, and the
/// project's template it names (ADR 0033).
#[derive(Debug, Clone, Default)]
pub struct Pick<'a> {
    pub asked: Option<(Level, String)>,
    pub template: Option<&'a str>,
}

/// A worker as `list_agents` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerState {
    pub worker: Worker,
    pub status: AgentStatus,
    /// Its review item, once it has one.
    pub review: Option<(ReviewId, ReviewState)>,
    /// Its questions for the person nobody answered yet: an idle worker
    /// with any waits for the person, it is neither at work nor done.
    pub asks_person: Vec<EntryId>,
}

/// A part of a worker's transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub messages: Vec<AgentMessage>,
    /// Where the next call continues.
    pub next: usize,
}

impl Core {
    /// `spawn_agent`: starts a worker of the caller's task; with
    /// `skip_setup`, without the project's worktree setup steps.
    pub async fn spawn_agent(
        &self,
        caller: &ToolCaller,
        name: &str,
        task: &str,
        skip_setup: bool,
    ) -> Result<Worker> {
        self.spawn_agent_at(caller, name, None, task, skip_setup, Pick::default())
            .await
    }

    /// [`Core::spawn_agent`] with the level the coordinator `asked` for
    /// and why, unless the person or Settings fixed the task's
    /// (`docs/specs/model-effort.md`), with the `title` the person
    /// reads instead of `name`, which stays the agents' id for it, and
    /// with the project's `template` it names (ADR 0033).
    pub async fn spawn_agent_at(
        &self,
        caller: &ToolCaller,
        name: &str,
        title: Option<&str>,
        task: &str,
        skip_setup: bool,
        pick: Pick<'_>,
    ) -> Result<Worker> {
        coordinator(caller)?;
        tasks::spawn(
            self,
            &caller.session,
            name.to_owned(),
            title.map(str::to_owned),
            task.to_owned(),
            skip_setup,
            pick,
        )
        .await
    }

    /// `list_agents`: the caller's workers, oldest first.
    pub fn list_agents(&self, caller: &ToolCaller) -> Result<Vec<WorkerState>> {
        coordinator(caller)?;
        let task = tasks::of_coordinator(self, &caller.session)?;
        task.workers
            .into_iter()
            .map(|worker| {
                let status = self
                    .sessions()
                    .find(&worker.session, |s| s.status().clone())?;
                let review = review::of_session(self, &worker.session).map(|r| (r.id, r.state));
                let asks_person = tasks::asks_person_of(self, &worker.session);
                Ok(WorkerState {
                    worker,
                    status,
                    review,
                    asks_person,
                })
            })
            .collect()
    }

    /// `read_output`: up to `max` messages of a worker's transcript from
    /// index `since`.
    pub fn read_output(
        &self,
        caller: &ToolCaller,
        agent: &SessionId,
        since: usize,
        max: usize,
    ) -> Result<Output> {
        let worker = self.worker_of(caller, agent)?;
        let transcript = self.sessions().find(&worker.session, |s| s.transcript())?;
        let messages: Vec<AgentMessage> = transcript
            .into_iter()
            .skip(since)
            .take(max.clamp(1, MAX_OUTPUT_MESSAGES))
            .collect();
        Ok(Output {
            next: since + messages.len(),
            messages,
        })
    }

    /// `send_message`: the running worker's next message. An ended worker
    /// stays ended: resuming one, perhaps one the person stopped, is the
    /// person's choice, not the coordinator's.
    pub async fn send_message(
        &self,
        caller: &ToolCaller,
        agent: &SessionId,
        text: &str,
    ) -> Result<()> {
        let worker = self.worker_of(caller, agent)?;
        let parts = vec![(text.to_owned(), MessageFrom::Coordinator)];
        let session = worker.session.clone();
        let err = match agents::send(&self.agents_ctx(), worker.session, parts.clone()) {
            Ok(()) => return Ok(()),
            Err(err) => err,
        };
        let status = self.sessions().find(&session, |s| s.status().clone()).ok();
        if err.code != ErrorCode::Conflict || !status.as_ref().is_none_or(|s| s.is_ended()) {
            return Err(err);
        }
        // A worker that failed goes on with the message, as the person's
        // Resume would: the coordinator leads the task (`docs/vision.md`).
        // One someone stopped stays stopped.
        if matches!(status, Some(AgentStatus::Failed { .. }))
            && !super::tasks::stopped(self, &caller.session)
        {
            return agents::resume(&self.agents_ctx(), session, parts)
                .await
                .map(drop);
        }
        Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!(
                "worker {} was stopped ({}); only the person can resume it. \
                 Start a new worker if the task needs one.",
                worker.name, err.message
            ),
        ))
    }

    /// `set_steps`: the task's plan as steps worded for it, done before
    /// `current` (from 0) and that one being worked on; `current` at the end
    /// marks every step done (ADR 0028). The lead's own task only.
    pub fn set_steps(&self, caller: &ToolCaller, steps: &[String], current: usize) -> Result<()> {
        coordinator(caller)?;
        let invalid = |why: &str| ProtocolError::new(ErrorCode::BadRequest, why.to_owned());
        if steps.is_empty() || steps.len() > MAX_STEPS {
            return Err(invalid("give 1 to 8 steps"));
        }
        if current > steps.len() {
            return Err(invalid("current is past the last step"));
        }
        let mut plan = Vec::new();
        for (at, text) in steps.iter().enumerate() {
            // The lead writes them and the person reads them: characters
            // that reverse or hide text go, as in a part's title.
            let text: String = text
                .chars()
                .filter(|c| c.is_control() || !crate::untrusted::hides_text(*c))
                .collect();
            let text = text.trim();
            if text.is_empty()
                || text.chars().any(char::is_control)
                || text.chars().count() > MAX_STEP
            {
                return Err(invalid("each step is one line of 1 to 120 characters"));
            }
            let state = match at.cmp(&current) {
                std::cmp::Ordering::Less => StepState::Done,
                std::cmp::Ordering::Equal => StepState::Now,
                std::cmp::Ordering::Greater => StepState::Next,
            };
            plan.push(Step {
                text: text.to_owned(),
                state,
            });
        }
        let entry = tasks::of_coordinator(self, &caller.session)?;
        {
            let state = self.orchestration_state();
            let mut guard = state.lock();
            let Some(task) = guard.tasks.iter_mut().find(|t| t.id == entry.id) else {
                return Ok(());
            };
            task.steps = plan;
            state.save(&guard);
        }
        self.emit(OrchestrationEvent::Changed {
            project: entry.project,
            task: entry.id,
        });
        Ok(())
    }

    /// `stop_agent`: stops a worker; its worktree and review stay.
    pub fn stop_agent(&self, caller: &ToolCaller, agent: &SessionId) -> Result<()> {
        let worker = self.worker_of(caller, agent)?;
        super::lead::stopped_by_lead(self, &worker.session);
        agents::stop(&self.agents_ctx(), worker.session)
    }

    /// `request_review`: puts a worker's work in the inbox with `summary`.
    /// A worker names no agent; a coordinator names one of its workers.
    pub async fn request_review(
        &self,
        caller: &ToolCaller,
        agent: Option<&SessionId>,
        summary: &str,
    ) -> Result<ReviewItem> {
        let session = match (caller.role, agent) {
            (ToolRole::Worker, None) => caller.session.clone(),
            (ToolRole::Worker, Some(_)) => {
                return Err(forbidden(
                    "a worker may ask for a review of its own work only",
                ));
            }
            (ToolRole::Coordinator, Some(agent)) => {
                let session = self.worker_of(caller, agent)?.session;
                if review::of_session(self, &session).is_some_and(|e| e.requested) {
                    // The worker's own summary is what the person reads.
                    return Err(ProtocolError::new(
                        ErrorCode::Conflict,
                        "this worker already asked for review with its own summary",
                    ));
                }
                session
            }
            (ToolRole::Coordinator, None) => {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "name the worker whose work to review (agent_id)",
                ));
            }
        };
        if summary.trim().is_empty() {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "the summary is empty",
            ));
        }
        let entry = review::request(self, &session, summary.to_owned())?;
        if entry.mode == SessionMode::Isolated {
            super::check::start(self, &entry).await;
        }
        // A worker asked for while idle has no turn end to come.
        super::auto_keep::consider(self, &session);
        // An idle worker that asks for review makes room.
        super::slots::start_queued(self, &caller.project);
        // The coordinator hears of it when the worker's turn ends
        // (`tasks::turn_ended`): the worker may still be writing its report.
        if caller.role == ToolRole::Worker {
            if worker_busy(self, &session) {
                super::lead::asked_in_turn(self, &session);
            } else {
                tasks::tell_coordinator(self, &session, "asked for review");
            }
        }
        review::item(self, &entry).await
    }

    /// `open_in_ui`: asks the UI to show something of the caller's project.
    pub fn open_in_ui(&self, caller: &ToolCaller, target: ShowTarget) -> Result<()> {
        let target = match target {
            ShowTarget::File { path, line } => ShowTarget::File {
                path: shown_file(&path)?,
                line,
            },
            ShowTarget::Agent { session } => {
                let project = self.sessions().find(&session, |s| s.info().project)?;
                if project != caller.project {
                    return Err(not_found(format!("session {}", session.0)));
                }
                ShowTarget::Agent { session }
            }
            ShowTarget::Review { id } => {
                let found = self
                    .orchestration_state()
                    .lock()
                    .reviews
                    .iter()
                    .any(|r| r.id == id && r.project == caller.project);
                if !found {
                    return Err(not_found(format!("review {}", id.0)));
                }
                ShowTarget::Review { id }
            }
            // Only a ready server of the caller's own work dir, shown in the caller's task.
            ShowTarget::Server { id, .. } => {
                self.shown_server(caller, &id)?;
                ShowTarget::Server {
                    id,
                    session: caller.session.clone(),
                }
            }
        };
        self.emit(OrchestrationEvent::Show {
            project: caller.project.clone(),
            target,
        });
        Ok(())
    }

    /// A worker of the caller's task.
    fn worker_of(&self, caller: &ToolCaller, agent: &SessionId) -> Result<Worker> {
        coordinator(caller)?;
        tasks::of_coordinator(self, &caller.session)?
            .workers
            .into_iter()
            .find(|w| &w.session == agent)
            .ok_or_else(|| not_found(format!("worker {} in this task", agent.0)))
    }
}

fn coordinator(caller: &ToolCaller) -> Result<()> {
    match caller.role {
        ToolRole::Coordinator => Ok(()),
        ToolRole::Worker => Err(forbidden("only the task's coordinator may manage workers")),
    }
}

/// The project-relative file `raw` names for `open_in_ui`. Beyond what
/// [`RelPath::parse`] refuses (absolute, UNC, rooted paths, a drive in the
/// first segment, or in any segment on Windows, `..`), this also refuses:
/// - a segment starting with `~`, `$` or `%`, which a shell or a person reads
///   as a home folder or a variable (stricter than the approval cards, which
///   look at the start of the path only);
/// - a `:` in any segment: on Windows `a.rs:x` names a stream and `src/C:a`
///   a drive, and the path should mean the same file everywhere;
/// - the project root itself, which is not a file.
pub(super) fn shown_file(raw: &str) -> Result<String> {
    // Checked before parsing, so the answer is the same on every platform.
    if raw.contains(':') {
        return Err(forbidden(format!(
            "path {raw:?} may name a drive or a stream"
        )));
    }
    let path = RelPath::parse(raw)?;
    if path.is_root() {
        return Err(ProtocolError::new(ErrorCode::BadRequest, "name a file"));
    }
    let segments = || path.as_str().split('/');
    if segments().any(|s| s.starts_with(['~', '$', '%'])) {
        return Err(forbidden(format!(
            "path {raw:?} may name a home folder or a variable"
        )));
    }
    Ok(path.to_string())
}

/// Whether `session` is in the middle of a turn: its turn's end tells the
/// coordinator instead.
fn worker_busy(core: &crate::Core, session: &SessionId) -> bool {
    core.sessions()
        .find(session, |s| {
            matches!(
                s.status(),
                crate::protocol::agents::AgentStatus::Working
                    | crate::protocol::agents::AgentStatus::WaitingForApproval
            )
        })
        .unwrap_or(false)
}
