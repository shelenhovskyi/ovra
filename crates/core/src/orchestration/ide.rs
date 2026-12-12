//! What Ovra's IDE tools do, for `ovra-mcp-server` (task 3.C). Every call
//! names its caller; a coordinator reaches only its own task's workers, and
//! a worker only itself.

use super::{Result, forbidden, not_found, review, tasks};
use crate::Core;
use crate::agents;
use crate::path::RelPath;
use crate::protocol::agents::{AgentMessage, AgentStatus, MessageFrom, SessionId, SessionMode};
use crate::protocol::board::EntryId;
use crate::protocol::coordinator::Said;
use crate::protocol::levels::Level;
use crate::protocol::orchestration::{OrchestrationEvent, ShowTarget, Step, StepState, Worker};
use crate::protocol::review::{ReviewId, ReviewItem, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{ToolCaller, ToolRole};

/// Most messages one `read_output` call returns.
const MAX_OUTPUT_MESSAGES: usize = 200;

/// Characters of messages one `read_output` call returns unless asked
/// for fewer, so that a long log never overflows the reader's limit.
pub const OUTPUT_CHARS: usize = 40_000;

/// Characters one message takes at most in `read_output`; a longer one
/// keeps its start and end.
const MESSAGE_CHARS: usize = 6_000;

/// Characters a failed tool's output takes in the text-only mode.
const ERROR_CHARS: usize = 2_000;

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
    /// What a queued worker waits for, in words: it has not started.
    pub waits_for: Option<&'static str>,
}

/// A part of a worker's transcript.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub messages: Vec<AgentMessage>,
    /// Where the next call continues.
    pub next: usize,
    /// Messages in the whole transcript.
    pub total: usize,
}

/// Which part of a worker's transcript `read_output` returns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutputQuery {
    /// Index of the first message.
    pub since: usize,
    /// The last this many messages instead, counted in the mode asked for.
    pub tail: Option<usize>,
    /// Most messages.
    pub max: usize,
    /// Only what the agent and the person wrote, and errors: no tool
    /// calls and no tool output that did not fail.
    pub text_only: bool,
    /// Most characters of messages, as JSON; at least one message comes.
    pub max_chars: usize,
}

impl OutputQuery {
    /// Up to `max` messages from `since`, everything, within [`OUTPUT_CHARS`].
    pub fn from(since: usize, max: usize) -> Self {
        Self {
            since,
            tail: None,
            max,
            text_only: false,
            max_chars: OUTPUT_CHARS,
        }
    }
}

/// What a worker's `request_review` asks its Keep to do with git.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewGit {
    /// The commit message.
    pub commit: String,
    /// Push the folder's branch after the commit.
    pub push: bool,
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
        super::share::leaves_room(self, &caller.session).await?;
        agents::wrote_to_agent(&self.agents_ctx(), &caller.session, task);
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

    /// Refuses a new worker for `files` (its `spawn_agent` claim) that
    /// another worker of the caller's task already holds and can go on
    /// with: that one has the files read, and a new one would read them all
    /// again and rewrite them (owner, 2026-12-08). Before any is set up.
    pub fn spawn_check(&self, caller: &ToolCaller, name: &str, files: &[String]) -> Result<()> {
        coordinator(caller)?;
        if files.is_empty() {
            return Ok(());
        }
        let task = tasks::of_coordinator(self, &caller.session)?;
        let Some((holder, path)) = super::board::holder(self, &task, name, files) else {
            return Ok(());
        };
        Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!(
                "worker {holder} already holds {path} and has read what it did there; \
                 give it this work with send_message: it goes on in its own session and \
                 copy. Start a new worker only for files no worker holds."
            ),
        ))
    }

    /// `list_agents`: the caller's workers, oldest first.
    pub async fn list_agents(&self, caller: &ToolCaller) -> Result<Vec<WorkerState>> {
        coordinator(caller)?;
        let task = tasks::of_coordinator(self, &caller.session)?;
        let mut out = Vec::new();
        for worker in task.workers {
            let status = self
                .sessions()
                .find(&worker.session, |s| s.status().clone())?;
            let review = match review::of_session(self, &worker.session) {
                // An open item shows as the person's review list shows it:
                // one in a worktree that changed nothing is none, asked
                // for or not.
                Some(r) if r.state == ReviewState::Open => {
                    let changed = review::item(self, &r)
                        .await
                        .is_ok_and(|i| !i.files.is_empty() || !i.git_changes.is_empty());
                    let shown = changed || (r.requested && r.mode != SessionMode::Isolated);
                    shown.then_some((r.id, r.state))
                }
                other => other.map(|r| (r.id, r.state)),
            };
            let asks_person = tasks::asks_person_of(self, &worker.session);
            let waits_for =
                (status == AgentStatus::Queued).then(|| crate::resources::waits_for(self));
            out.push(WorkerState {
                worker,
                status,
                review,
                asks_person,
                waits_for,
            });
        }
        Ok(out)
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
        self.read_output_by(caller, agent, &OutputQuery::from(since, max))
    }

    /// [`Core::read_output`] for any [`OutputQuery`].
    pub fn read_output_by(
        &self,
        caller: &ToolCaller,
        agent: &SessionId,
        query: &OutputQuery,
    ) -> Result<Output> {
        let worker = self.worker_of(caller, agent)?;
        let (transcript, _) = self.sessions().messages(&worker.session)?;
        Ok(window(&transcript, query))
    }

    /// `send_message`: the worker's next message, in its own session: it
    /// goes on with all it read and did. One that failed, or that the lead
    /// stopped itself, goes on with it too; one the person stopped stays
    /// stopped: resuming it is the person's choice, not the lead's.
    pub async fn send_message(
        &self,
        caller: &ToolCaller,
        agent: &SessionId,
        text: &str,
    ) -> Result<()> {
        let worker = self.worker_of(caller, agent)?;
        // Three failed attempts stop a part: only the person goes on with it.
        if super::parts::stopped_by_failures(self, &worker.session) {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("worker {} {}", worker.name, super::parts::stop_line()),
            ));
        }
        let parts = vec![(text.to_owned(), MessageFrom::Coordinator)];
        let session = worker.session.clone();
        // The lead's reply after this call stays in the person's language.
        agents::wrote_to_agent(&self.agents_ctx(), &caller.session, text);
        let err = match agents::send(&self.agents_ctx(), worker.session, parts.clone()) {
            Ok(()) => return Ok(()),
            Err(err) => err,
        };
        let ended = self
            .sessions()
            .find(&session, |s| s.status().is_ended())
            .unwrap_or(true);
        if err.code != ErrorCode::Conflict || !ended {
            return Err(err);
        }
        // A worker that failed goes on with the message, as the person's
        // Resume would: the coordinator leads the task (`docs/vision.md`).
        // So does one the lead stopped itself: its stop is no end, and a new
        // worker would read everything again (owner, 2026-12-08). One the
        // person stopped stays stopped.
        if super::lead::resumable(self, &session) && !super::tasks::stopped(self, &caller.session) {
            // Within the task's pace, as a new worker would be.
            if let Some(full) = tasks::full(self, &caller.session) {
                return Err(ProtocolError::new(ErrorCode::Conflict, full));
            }
            agents::resume(&self.agents_ctx(), session.clone(), parts).await?;
            // The person stopped the task while it started again: it stops
            // with its task, as `stop_workers_of` missed it.
            if super::tasks::stopped(self, &caller.session) {
                let _ = agents::stop(&self.agents_ctx(), session);
                return Err(ProtocolError::new(
                    ErrorCode::Conflict,
                    "the task was stopped".to_owned(),
                ));
            }
            return Ok(());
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
        let done = |steps: &[Step]| steps.iter().filter(|s| s.state == StepState::Done).count();
        let first;
        let texts: Vec<String> = plan.iter().map(|s| s.text.clone()).collect();
        let finished = {
            let state = self.orchestration_state();
            let mut guard = state.lock();
            let started = guard
                .coordinator
                .get(&entry.project)
                .is_some_and(|c| c.started(&entry.id).is_some());
            let Some(task) = guard.tasks.iter_mut().find(|t| t.id == entry.id) else {
                return Ok(());
            };
            let before = done(&task.steps);
            first = task.steps.is_empty() && started;
            let now = done(&plan);
            // The last step's end is the task's report.
            let finished = (started && now > before && now < plan.len())
                .then(|| (plan[now - 1].text.clone(), now, plan.len()));
            task.steps = plan;
            state.save(&guard);
            finished
        };
        if let Some((step, done, of)) = finished
            && super::reports::says_steps(self, &entry.project)
        {
            super::coordinator::say(
                self,
                &entry.project,
                Said::Step {
                    task: entry.id.clone(),
                    session: entry.coordinator.clone(),
                    step,
                    done: u8::try_from(done).unwrap_or(u8::MAX),
                    of: u8::try_from(of).unwrap_or(u8::MAX),
                },
            );
        }
        // The first plan of a task the person asked for in the
        // conversation: the Coordinator checks it against their words.
        if first {
            super::plan_check::first_plan(
                self,
                &entry.project,
                &entry.id,
                caller.session.clone(),
                texts,
            );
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
        agents::stop_by_lead(&self.agents_ctx(), worker.session)
    }

    /// `request_review`: puts a worker's work in the inbox with `summary`.
    /// A worker names no agent; a coordinator names one of its workers.
    pub async fn request_review(
        &self,
        caller: &ToolCaller,
        agent: Option<&SessionId>,
        summary: &str,
    ) -> Result<ReviewItem> {
        self.request_review_with(caller, agent, summary, None).await
    }

    /// [`Self::request_review`], and what Keep should do with git: commit
    /// with `git.commit`, then push when `git.push`
    /// (`docs/specs/task-git.md`).
    pub async fn request_review_with(
        &self,
        caller: &ToolCaller,
        agent: Option<&SessionId>,
        summary: &str,
        git: Option<ReviewGit>,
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
        let wants = match git {
            Some(ReviewGit { commit, push }) => Some(review::Wants {
                commit: super::push::commit_message(&commit)?,
                push,
                committed: None,
            }),
            None => None,
        };
        let entry = review::request(self, &session, summary.to_owned(), wants)?;
        // The request describes the copy as it is now (ADR 0042 decision 8).
        super::parts::requested(self, caller.role, &session).await;
        // The lead hears of keys in the agent's lines with the request, so
        // it can have them taken out before the person looks.
        if caller.role == ToolRole::Worker
            && let Ok(warnings) = super::warnings::of(self, &entry).await
        {
            let said = super::leaks::lead_note(&warnings);
            review::update_unseen(self, &entry.id, |e| e.keys_said = said)?;
        }
        if entry.mode == SessionMode::Isolated {
            super::check::start(self, &entry).await;
            super::checker::begin(self, &entry).await;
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
                let said = super::leaks::said(self, &session);
                tasks::tell_coordinator(self, &session, &format!("asked for review{said}"));
            }
        }
        review::item(self, &entry).await
    }

    /// `react`: the caller reacts with `emoji` to the latest message it
    /// got, or the latest one with `words` (`docs/specs/reactions.md`).
    pub fn react(&self, caller: &ToolCaller, emoji: &str, words: Option<&str>) -> Result<()> {
        agents::reactions::agent(self.sessions(), &self.sink(), &caller.session, emoji, words)
    }

    /// `open_in_ui`: asks the UI to show something of the caller's project.
    pub fn open_in_ui(&self, caller: &ToolCaller, target: ShowTarget) -> Result<()> {
        let target = match target {
            // A page (without a line) shows in the caller's task's Preview, from its own work dir.
            ShowTarget::File { path, line } => {
                let path = shown_file(&path)?;
                match (line, crate::servers::page_path(&path)) {
                    (None, Ok(page)) => ShowTarget::Page {
                        path: page,
                        session: caller.session.clone(),
                    },
                    _ => ShowTarget::File { path, line },
                }
            }
            ShowTarget::Page { path, .. } | ShowTarget::ProjectPage { path } => ShowTarget::Page {
                path: crate::servers::page_path(&shown_file(&path)?)?,
                session: caller.session.clone(),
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

/// The part of `transcript` that `query` asks for.
pub(super) fn window(transcript: &[AgentMessage], query: &OutputQuery) -> Output {
    let total = transcript.len();
    let kept = |m: &AgentMessage| !query.text_only || is_text(m);
    let start = match query.tail {
        Some(n) => {
            let shown: Vec<usize> = (0..total).filter(|&i| kept(&transcript[i])).collect();
            shown
                .len()
                .checked_sub(n.max(1))
                .map_or(0, |first| shown[first])
        }
        None => query.since,
    };
    let max = query.max.clamp(1, MAX_OUTPUT_MESSAGES);
    let mut messages = Vec::new();
    let mut used = 0;
    let mut next = start;
    for (at, message) in transcript.iter().enumerate().skip(start) {
        if !kept(message) {
            next = at + 1;
            continue;
        }
        if messages.len() == max {
            break;
        }
        let message = shortened(message, query.text_only);
        let size = serde_json::to_string(&message).map_or(0, |t| t.chars().count());
        if !messages.is_empty() && used + size > query.max_chars {
            break;
        }
        used += size;
        messages.push(message);
        next = at + 1;
    }
    Output {
        messages,
        next,
        total,
    }
}

/// What the text-only mode shows: words, errors and turning points.
fn is_text(message: &AgentMessage) -> bool {
    match message {
        AgentMessage::UserText { .. }
        | AgentMessage::AssistantText { .. }
        | AgentMessage::Error { .. }
        | AgentMessage::PlanLimit { .. }
        | AgentMessage::Interrupted
        | AgentMessage::Compacted { .. }
        | AgentMessage::Cleared
        | AgentMessage::CommandStopped { .. }
        | AgentMessage::WentBack { .. }
        | AgentMessage::WentBackUndone => true,
        AgentMessage::ToolResult { is_error, .. } => *is_error,
        AgentMessage::ToolUse { .. }
        | AgentMessage::TurnEnd { .. }
        | AgentMessage::Reacted { .. }
        | AgentMessage::Edited { .. }
        | AgentMessage::Started { .. } => false,
    }
}

/// `message` with its long text cut to [`MESSAGE_CHARS`], keeping its
/// start and end, and without the time Ovra got it: the reader needs no
/// clock, and each one costs tokens.
fn shortened(message: &AgentMessage, text_only: bool) -> AgentMessage {
    use super::results::cut;
    let mut message = crate::agents::untimed(message.clone());
    match &mut message {
        AgentMessage::UserText { text, .. } | AgentMessage::AssistantText { text, .. } => {
            *text = cut(text, MESSAGE_CHARS);
        }
        AgentMessage::ToolResult { output, .. } => {
            *output = cut(
                output,
                if text_only {
                    ERROR_CHARS
                } else {
                    MESSAGE_CHARS
                },
            );
        }
        AgentMessage::Error { message } | AgentMessage::PlanLimit { message, .. } => {
            *message = cut(message, MESSAGE_CHARS);
        }
        AgentMessage::ToolUse { input, .. } => {
            let text = input.to_string();
            if text.chars().count() > MESSAGE_CHARS {
                *input = serde_json::Value::String(cut(&text, MESSAGE_CHARS));
            }
        }
        _ => {}
    }
    message
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::TurnUsage;

    fn log() -> Vec<AgentMessage> {
        vec![
            AgentMessage::UserText {
                at_ms: None,
                text: "check the app".into(),
                from: MessageFrom::Coordinator,
            },
            AgentMessage::ToolUse {
                id: "t1".into(),
                name: "Bash".into(),
                input: serde_json::json!({"command": "ls"}),
                call: Default::default(),
                parent: None,
            },
            AgentMessage::ToolResult {
                tool_use_id: "t1".into(),
                output: "x".repeat(70_000),
                is_error: false,
                parent: None,
            },
            AgentMessage::ToolResult {
                tool_use_id: "t2".into(),
                output: "no such device".into(),
                is_error: true,
                parent: None,
            },
            AgentMessage::AssistantText {
                at_ms: None,
                text: "Calendar opens.".into(),
                parent: None,
            },
            AgentMessage::TurnEnd {
                usage: TurnUsage::default(),
                point: None,
            },
        ]
    }

    fn kinds(output: &Output) -> Vec<String> {
        output
            .messages
            .iter()
            .map(|m| {
                serde_json::to_value(m).map_or_else(|_| String::new(), |v| v["kind"].to_string())
            })
            .collect()
    }

    #[test]
    fn a_long_log_comes_cut_and_within_the_size_limit() {
        let all = window(&log(), &OutputQuery::from(0, 50));
        assert_eq!((all.messages.len(), all.next, all.total), (6, 6, 6));
        let size: usize = all
            .messages
            .iter()
            .map(|m| serde_json::to_string(m).map_or(0, |t| t.len()))
            .sum();
        assert!(size < OUTPUT_CHARS, "{size}");
        let small = window(
            &log(),
            &OutputQuery {
                max_chars: 3_000,
                ..OutputQuery::from(0, 50)
            },
        );
        assert_eq!(small.next, 2, "the cut tool output waits for the next call");
        let one = window(
            &log(),
            &OutputQuery {
                max_chars: 10,
                ..OutputQuery::from(2, 50)
            },
        );
        assert_eq!(
            (one.messages.len(), one.next),
            (1, 3),
            "one message always comes"
        );
    }

    #[test]
    fn text_only_and_tail_leave_out_tool_traffic_and_start_at_the_end() {
        let text = OutputQuery {
            text_only: true,
            ..OutputQuery::from(0, 50)
        };
        let words = window(&log(), &text);
        assert_eq!(
            kinds(&words),
            ["\"user_text\"", "\"tool_result\"", "\"assistant_text\""]
        );
        assert_eq!(words.next, 6);
        let tail = window(
            &log(),
            &OutputQuery {
                tail: Some(2),
                ..text.clone()
            },
        );
        assert_eq!(kinds(&tail), ["\"tool_result\"", "\"assistant_text\""]);
        let last = window(
            &log(),
            &OutputQuery {
                tail: Some(1),
                ..OutputQuery::from(0, 50)
            },
        );
        assert_eq!(kinds(&last), ["\"turn_end\""]);
        let past = window(&log(), &OutputQuery::from(9, 50));
        assert!(past.messages.is_empty());
    }
}
