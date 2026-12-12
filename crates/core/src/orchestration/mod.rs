//! Orchestration and review state (`docs/specs/orchestration.md`): tasks of
//! a coordinator and its workers, their limits, review items, the holds
//! running sessions keep on their projects and workers on their worktrees,
//! and the answers to Ovra's own tools. Pure state: worktrees and agents
//! are reached through services.
//!
//! Lock order: this state's lock may be held while taking the sessions'
//! lock, never the other way round; sessions call in here only without
//! holding theirs.

mod after;
mod answer;
mod auto_keep;
mod behind;
mod board;
pub(crate) mod branch_name;
mod by_rules;
mod check;
mod checker;
mod cloud;
mod coordinator;
mod copies;
pub(crate) mod copy_turns;
pub(crate) mod direct;
mod elsewhere;
mod fair_diff;
mod follow;
mod git_facts;
mod graph;
mod hunks;
mod ide;
mod land;
mod landed;
mod later;
mod lead;
mod leaks;
pub(crate) mod lists;
pub(crate) mod looks;
mod merge;
mod merge_pr;
mod needs;
mod numbers;
mod other_tasks;
pub(crate) mod over;
mod overlap;
pub(crate) mod pace;
pub(crate) mod parts;
mod plan;
mod plan_check;
mod policy;
mod prepare;
mod publish;
mod push;
mod ready;
mod reports;
mod repos;
mod resolve;
mod restart;
mod results;
mod review;
mod saved;
mod setting;
mod settle;
mod setup;
mod shadow;
mod share;
mod slots;
mod state;
mod step;
mod tasks;
mod warnings;
mod watch;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub(crate) use board::{ask_for_folder, ask_once, claimed_write, person_asked, take_recommended};
pub use copies::CopiesCleaned;
pub use elsewhere::Started;
pub use ide::{OUTPUT_CHARS, Output, OutputQuery, Pick, ReviewGit, WorkerState};
pub use land::replies::ReplyDone;
pub use merge::{MergeArgs, MergeDone};
pub use other_tasks::{OtherTask, OtherTasks};
pub use policy::ovra_decides;
pub(crate) use policy::{IDE_TOOL_PREFIX, allowed_tools, always_allowable, decide};
pub use push::{PushArgs, Pushed};
pub(crate) use repos::{led_copies, linked, linked_projects, refuse_linked, works_with};

use crate::Core;
use crate::protocol::agents::{AgentStatus, SessionId};
use crate::protocol::orchestration::{OrchestrationEvent, OrchestrationRequest};
use crate::protocol::projects::ProjectId;
use crate::protocol::review::{ReviewEvent, ReviewRequest};
use crate::protocol::{ErrorCode, ProtocolError, Response};
use crate::services::SessionStore;

pub(crate) use cloud::start as start_cloud;
pub(crate) use coordinator::last_line as coordinator_last;
pub(crate) use copies::before_project_removed;
pub(crate) use lead::go_on_stopped;
pub(crate) use pace::{fable_refused, helpers as pace_helpers, of as pace_of};
pub(crate) use prepare::work_env;
pub(crate) use ready::forget_project as forget_ready_copy;
pub(crate) use restart::go_on as go_on_after_restart;
pub(crate) use review::{end_committed_keeps, review_folder, waits_for_review};
pub(crate) use saved::restore;
pub use settle::Settle;
pub(crate) use settle::{Written, person_wrote};
pub(crate) use shadow::{nudge as shadow_task, nudge_review as shadow_review};
pub(crate) use slots::{
    Reservation, capacity, computer, memory_guard, research_view as research_limit, reserve,
    reserve_research, set_computer, set_limit, set_research_limit, start_next_queued, start_queued,
    view as limit,
};
pub(crate) use step::turn_started;
pub(crate) use tasks::unless_cleaned;
pub(crate) use tasks::{Solo, start_solo};

type Result<T> = std::result::Result<T, ProtocolError>;

/// What a session's review compares: the working tree of `dir` against the
/// commit `base` (a worker's worktree and its start, or the main checkout
/// and a direct session's baseline).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Workspace {
    pub(crate) dir: PathBuf,
    pub(crate) base: String,
    /// `Worktrees::git_files` of `dir` when the session started, to show
    /// what changed in hooks and config (SEC-5); `None` if unknown.
    #[serde(default)]
    pub(crate) git: Option<BTreeMap<String, String>>,
}

#[derive(Debug)]
pub(crate) struct Orchestration {
    state: Mutex<State>,
    worktrees_dir: Option<PathBuf>,
    /// Keeps tasks and review items across restarts.
    store: Arc<dyn SessionStore>,
    /// What the store holds of the state; locked after the state.
    written: Mutex<saved::Written>,
    /// Looks of watched folders for Reviews to show ([`looks`]).
    looks: Arc<looks::Looks>,
    /// `review.list` readings shared by requests that wait together ([`lists`]).
    lists: lists::Lists,
    /// The Coordinator's answers, one at a time per project ([`answer`]).
    answers: answer::Queue,
    /// What the Coordinator holds back and has said of its tasks ([`lead`]).
    lead: lead::Lead,
    /// The task graph in the shadow (ADR 0042 stage 2).
    shadow: shadow::Shadow,
    /// A session found that the plan runs no Fable: Ultra runs as Max
    /// until Ovra starts again ([`pace`]).
    no_fable: std::sync::atomic::AtomicBool,
}

#[derive(Debug, Default)]
struct State {
    tasks: Vec<tasks::Entry>,
    tasks_made: u64,
    reviews: Vec<review::Entry>,
    reviews_made: u64,
    /// Sessions that hold their project open while they run.
    holds: BTreeSet<SessionId>,
    /// Sessions at work since their items were last made ready
    /// ([`review::waits_from_now`]); not saved.
    turned: BTreeSet<SessionId>,
    /// Workers whose worktree is watched while they run ([`watch`]).
    watches: BTreeSet<SessionId>,
    /// Each task's board ([`board`]).
    boards: BTreeMap<crate::protocol::orchestration::TaskId, board::Board>,
    /// Each project's Coordinator conversation ([`coordinator`]).
    coordinator: BTreeMap<ProjectId, coordinator::Log>,
    /// Each worker's changed paths as [`overlap`] last saw them; not saved.
    changed: BTreeMap<SessionId, BTreeSet<String>>,
    /// Worker pairs [`overlap`] already told of; not saved.
    overlaps: BTreeSet<(SessionId, SessionId)>,
    /// (changer, claimer) pairs [`overlap`] told of a change to a claimed
    /// file; not saved.
    claim_overlaps: BTreeSet<(SessionId, SessionId)>,
    /// Tasks each session started in other projects by a `StartTask`
    /// rule, and the sessions such starts made ([`elsewhere`]); not saved.
    by_rule: BTreeMap<SessionId, u32>,
    started_elsewhere: BTreeSet<SessionId>,
    /// The session that started each of those sessions' tasks, and that
    /// session's project's name, told once when the started one ends
    /// its turn ([`elsewhere::on_status`]); not saved.
    started_by: BTreeMap<SessionId, (SessionId, String)>,
    /// Places a person's starts took while their sessions are set up
    /// ([`slots::reserve`]); not saved.
    reserved: BTreeMap<ProjectId, usize>,
    /// How many agents may work at once ([`slots::limit`]), once read from
    /// the settings; not saved here.
    limit: Option<usize>,
    /// The same for research sessions ([`slots::reserve_research`]).
    reserved_research: BTreeMap<ProjectId, usize>,
    /// Workers whose worktree is being prepared ([`prepare`]).
    setups: BTreeMap<SessionId, tokio::task::AbortHandle>,
    /// Pull requests whose checks are polled ([`publish`]).
    polls: BTreeMap<crate::protocol::review::ReviewId, publish::Poll>,
    polls_made: u64,
    /// Each worker's latest check before review ([`check`]); not saved.
    checks: BTreeMap<SessionId, check::Run>,
    checks_made: u64,
    /// Checks the person let run without a sandbox, per project, as the
    /// words they run ([`check`]); for this run of Ovra.
    checks_allowed: BTreeSet<(ProjectId, Vec<String>)>,
    /// Each project's latest passed check times ([`check`]).
    check_times: BTreeMap<ProjectId, check::Times>,
    /// Each project's copy made ahead ([`ready`]).
    ready: BTreeMap<ProjectId, ready::Ready>,
    /// Projects whose folder a Keep, a Replace or their Undo writes now
    /// (`review::Claim`); not saved.
    writing: BTreeSet<ProjectId>,
    /// Wakes what waits for another write to a project's folder to end.
    write_ended: std::sync::Arc<tokio::sync::Notify>,
    /// Checks before Keep that run, by item ([`checker`]); not saved.
    checkers: BTreeMap<crate::protocol::review::ReviewId, checker::Running>,
    /// How each item's latest check before Keep ended ([`checker`]); not
    /// saved: after a restart the check runs again.
    checked: BTreeMap<crate::protocol::review::ReviewId, checker::Checked>,
    /// Starts of checks before Keep made so far, naming each claim.
    checker_claims: u64,
    /// The person's latest words each task's lead heard ([`settle`]); not
    /// saved.
    heard: BTreeMap<SessionId, settle::Heard>,
    /// Sessions a restart cut off that wait for a place to go on, oldest
    /// first ([`restart`]); not saved: they stay cut off on disk.
    go_on: Vec<SessionId>,
    /// Messages each session sent to each other task (`message_task`,
    /// [`other_tasks`]); not saved.
    task_messages: BTreeMap<(SessionId, SessionId), u32>,
    /// Each part's latest turn, by its number in `turns_started`, with its
    /// copy's tree as it started once read ([`parts`]); not saved.
    turn_trees: BTreeMap<SessionId, (u64, Option<String>)>,
    /// Parts' turns started since Ovra started ([`parts`]).
    turns_started: u64,
    /// Each part's failed attempts in a row ([`parts`]); not saved: a
    /// restart starts the count again.
    failures: BTreeMap<SessionId, u32>,
    /// Parts' turn ends being read or waiting to be, by part
    /// ([`parts::ending`]); not saved.
    ending: BTreeMap<SessionId, u32>,
    /// Each part's turn ends are read one at a time ([`parts`]).
    reads: BTreeMap<SessionId, std::sync::Arc<tokio::sync::Mutex<()>>>,
    /// Parts Ovra sent its finish note ([`parts`]); not saved.
    finishing: BTreeSet<SessionId>,
    /// Each task's numbers ([`numbers`]), kept after the task is gone.
    numbers: BTreeMap<crate::protocol::orchestration::TaskId, crate::protocol::stats::TaskNumbers>,
}

impl Orchestration {
    /// The state as last saved in `store`; [`restore`] then checks it
    /// against the sessions that are kept.
    pub(crate) fn new(worktrees_dir: Option<PathBuf>, store: Arc<dyn SessionStore>) -> Self {
        let (state, written) = saved::load(store.as_ref());
        Self {
            state: Mutex::new(state),
            written: Mutex::new(written),
            worktrees_dir,
            store,
            looks: Arc::default(),
            lists: lists::Lists::default(),
            answers: answer::Queue::default(),
            lead: lead::Lead::default(),
            shadow: shadow::Shadow::default(),
            no_fable: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub(crate) fn no_fable(&self) -> &std::sync::atomic::AtomicBool {
        &self.no_fable
    }

    pub(crate) fn looks(&self) -> &Arc<looks::Looks> {
        &self.looks
    }

    pub(crate) fn lists(&self) -> &lists::Lists {
        &self.lists
    }

    /// Saves `state`; call it with the lock held, so saves keep their order.
    /// A failed save only means the change is not kept.
    fn save(&self, state: &State) {
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        saved::save(self.store.as_ref(), state, &mut written);
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub(crate) async fn coordinator(
    core: &Core,
    request: crate::protocol::coordinator::CoordinatorRequest,
    by: &crate::protocol::audit::DecidedBy,
) -> Result<Response> {
    use crate::protocol::coordinator::{CoordinatorRequest, CoordinatorResponse};
    match request {
        CoordinatorRequest::Plan { project } => {
            core.project_store().get(&project)?;
            Ok(Response::Coordinator(CoordinatorResponse::Plan(
                plan::read(core, &project).await,
            )))
        }
        CoordinatorRequest::SetPlan { project, on } => {
            core.project_store().get(&project)?;
            plan::set_on(core, &project, on)?;
            plan::changed(core, &project).await;
            Ok(Response::Ok(crate::protocol::OkResponse::Ok))
        }
        CoordinatorRequest::ApplySettings {
            project,
            id,
            time_zone,
        } => {
            // Home's and a group's lines save skills (ADR 0038).
            if !over::is_over(&project) {
                core.project_store().get(&project)?;
            }
            setting::apply(core, &project, id, time_zone).await?;
            Ok(Response::Ok(crate::protocol::OkResponse::Ok))
        }
        request @ (CoordinatorRequest::Later { .. }
        | CoordinatorRequest::LaterAdd { .. }
        | CoordinatorRequest::LaterEdit { .. }
        | CoordinatorRequest::LaterDrop { .. }
        | CoordinatorRequest::LaterUndrop { .. }
        | CoordinatorRequest::LaterMove { .. }
        | CoordinatorRequest::LaterStart { .. }) => later::handle(core, request, by),
        request => coordinator::handle(core, request, by),
    }
}

pub(crate) async fn review(core: &Core, request: ReviewRequest) -> Result<Response> {
    review::handle(core, request).await
}

pub(crate) async fn pull_request(
    core: &Core,
    request: crate::protocol::pr::PrRequest,
) -> Result<Response> {
    publish::handle(core, request).await
}

/// Whether `session` leads a task.
/// Each task's numbers (`stats.tasks`).
pub(crate) fn task_numbers(
    core: &Core,
    project: Option<&ProjectId>,
) -> Vec<crate::protocol::stats::TaskNumbers> {
    numbers::list(core, project)
}

pub(crate) fn leads_a_task(core: &Core, session: &SessionId) -> bool {
    tasks::of_coordinator(core, session).is_ok()
}

/// Whether `session` is a part of a split task: it talks to its lead,
/// never to the person.
pub(crate) fn is_part(core: &Core, session: &SessionId) -> bool {
    tasks::of_worker(core, session).is_some_and(|t| !t.solo)
}

/// Runs `f` on the sessions of the task `session` belongs to, the
/// coordinator first, then its parts (`session` alone outside a task),
/// with the task list held: no part joins meanwhile. A part that joins
/// later takes its coordinator's access level under the same lock
/// ([`tasks::spawn`]), so a task shares one level (ADR 0019).
pub(crate) fn with_task_sessions<T>(
    core: &Core,
    session: &SessionId,
    f: impl FnOnce(&[SessionId]) -> T,
) -> T {
    with_task_caps(core, session, |task| {
        let ids: Vec<SessionId> = task.iter().map(|(id, _)| id.clone()).collect();
        f(&ids)
    })
}

/// [`with_task_sessions`] with each part's most access from its template
/// (ADR 0033); `None` for the lead and parts without one.
pub(crate) fn with_task_caps<T>(
    core: &Core,
    session: &SessionId,
    f: impl FnOnce(&[(SessionId, Option<crate::protocol::policy::AccessLevel>)]) -> T,
) -> T {
    let state = core.orchestration_state();
    let guard = state.lock();
    let task = guard
        .tasks
        .iter()
        .find(|t| &t.coordinator == session || t.workers.iter().any(|w| &w.session == session));
    let sessions = match task {
        Some(task) => {
            let mut sessions = vec![(task.coordinator.clone(), None)];
            for worker in &task.workers {
                if !sessions.iter().any(|(id, _)| id == &worker.session) {
                    sessions.push((worker.session.clone(), worker.access_cap));
                }
            }
            sessions
        }
        None => vec![(session.clone(), None)],
    };
    f(&sessions)
}

pub(crate) use board::Waiting as BoardWaiting;

/// What waits for `session` on its task's board, as the text that goes
/// with the message starting its next turn; it stays queued until
/// [`board_delivered`].
pub(crate) fn board_waiting(core: &Core, session: &SessionId) -> Option<BoardWaiting> {
    board::waiting(core, session)
}

/// The message carrying `waiting` reached `session`: off the queue.
pub(crate) fn board_delivered(core: &Core, session: &SessionId, waiting: BoardWaiting) {
    board::delivered(core, session, waiting);
}

/// Project `project`'s merge setting was chosen in its setup
/// (`team.set_more`): Ovra's waiting merge question is settled.
pub(crate) fn merge_setting_chosen(core: &Core, project: &ProjectId) {
    merge_pr::chosen_elsewhere(core, project);
}

pub(crate) fn board(
    core: &Core,
    request: crate::protocol::board::BoardRequest,
    by: &crate::protocol::audit::DecidedBy,
) -> Result<Response> {
    board::handle(core, request, by)
}

pub(crate) async fn orchestration(core: &Core, request: OrchestrationRequest) -> Result<Response> {
    tasks::handle(core, request).await
}

/// The window hid `hidden` (archived tasks and their parts): the
/// questions of each task it leads ask nothing any more.
pub(crate) fn archived(core: &Core, before: &[SessionId], hidden: &[SessionId]) {
    for session in hidden.iter().filter(|s| !before.contains(s)) {
        board::withdraw_open(core, session, "the person archived the task.");
    }
}

/// Called whenever a session changes state (and with `starting` when it
/// starts or resumes). A running session holds its project like an open
/// window does, so its review diff stays live; the end lets go.
/// `session` started or stopped waiting for its plan's limit: its task
/// looks again whether it still works.
pub(crate) fn on_plan_wait(core: &Core, session: &SessionId) {
    lead::on_status(core, session);
}

/// Whether Ovra stopped `session` to start it again at its new access
/// level (`agents::relaunch`).
fn relaunching(core: &Core, session: &SessionId) -> bool {
    core.sessions()
        .find(session, |s| s.relaunching())
        .unwrap_or(false)
}

/// `session` was stopped to start again at its new access level and could
/// not: its task hears it stopped, as after any stop.
pub(crate) fn relaunch_failed(core: &Core, session: &SessionId) {
    tasks::tell_coordinator(core, session, "stopped");
}

/// A part of a task looks stuck (`agents/stuck.rs`): its lead hears it
/// once per hint, not per new count, so it can redirect or stop the part
/// before the person ever has to (`docs/specs/coordinator-smarter.md`, S7).
/// The note's first line is the one the person reads, short; what the lead
/// needs goes on the next line, which the person never sees.
pub(crate) fn on_stuck(core: &Core, session: &SessionId, stuck: &crate::protocol::agents::Stuck) {
    use crate::protocol::agents::Stuck;
    let (line, detail) = match stuck {
        Stuck::Repeating { name, times, .. } => (
            "seems stuck",
            format!(
                "It made the same {} call {times} times with the same result.",
                crate::untrusted::untrusted("agent", name)
            ),
        ),
        Stuck::Failing { times } => (
            "keeps failing",
            format!("Its last {times} tool calls failed."),
        ),
        Stuck::Silent { minutes } => (
            "has gone quiet",
            format!("It has shown nothing for {minutes} minutes while it works."),
        ),
        Stuck::Spinning { steps, .. } => (
            "may be going in circles",
            format!(
                "{steps} of its steps since a file of its last changed repeat calls it made \
                 already."
            ),
        ),
    };
    tasks::tell_coordinator(
        core,
        session,
        &format!(
            "{line}.\n{detail} Read its output, then send it another way or stop it; if its \
             work is fine as it goes, end your turn without a word"
        ),
    );
}

pub(crate) fn on_status(core: &Core, session: &SessionId, status: &AgentStatus) {
    let Ok(project) = core.sessions().find(session, |s| s.info().project) else {
        return;
    };
    check::on_status(core, session, status);
    checker::on_status(core, session, status);
    shadow::nudge_session(core, session);
    lead::on_status(core, session);
    if *status == AgentStatus::Idle || status.is_ended() {
        elsewhere::on_status(core, session);
    }
    if status.is_ended() {
        lead::take_asked(core, session);
        numbers::refresh(core, session);
    }
    if *status != AgentStatus::Idle && !status.is_ended() {
        review::turn_started(core, session);
    }
    if *status == AgentStatus::Idle || status.is_ended() {
        review::waits_from_now(core, session);
        merge::turn_over(core, session);
    }
    let state = core.orchestration_state();
    if *status == AgentStatus::Starting {
        tasks::set_ended(core, session, false);
        if !state.lock().holds.contains(session) {
            // Without a watcher (a front end without file access) the
            // session simply holds nothing.
            if let Ok(root) = core.root(&project)
                && core.acquire(&project, root).is_ok()
            {
                state.lock().holds.insert(session.clone());
            }
        }
        // A resumed worker; a new one starts its watch once spawned.
        watch::start(core, session);
        return;
    }
    // Only a stop someone asked for ends a task: a process that exits on
    // its own, or because Ovra itself shuts down, may be resumed.
    // A stop to start again at a new access level is neither.
    let asked_to_stop = core
        .sessions()
        .find(session, |s| s.stopping() && !s.relaunching())
        .unwrap_or(false);
    if status.is_ended() && asked_to_stop {
        tasks::set_ended(core, session, true);
        board::withdraw_open(core, session, "the person stopped the task.");
    }
    tasks::lead_ended(core, session, status, asked_to_stop);
    if status.is_ended() && state.lock().holds.remove(session) {
        core.release(&project);
    }
    if status.is_ended() {
        watch::stop(core, session);
        prepare::abort(core, session);
    }
    if *status == AgentStatus::Stopped {
        tasks::stop_workers_of(core, session);
    }
    match status {
        AgentStatus::Working => {
            board::settle_from_report(core, session, false);
            board::settle_quoted(core, session);
        }
        AgentStatus::Idle => {
            board::settle_from_report(core, session, true);
            board::settle_quoted(core, session);
            board::ask_from_report(core, session);
            tasks::turn_ended(core, session);
            numbers::refresh(core, session);
            landed::consider(core, session);
            auto_keep::consider(core, session);
        }
        // A stop its lead made itself is no news to the lead.
        // Nor is one Ovra made to start it again at a new access level.
        AgentStatus::Stopped
            if !relaunching(core, session) && !lead::stopped_by_lead(core, session) =>
        {
            tasks::tell_coordinator(core, session, "stopped");
        }
        AgentStatus::Failed { message } => {
            // The runtime's error may quote the CLI or a hook: one short
            // line that cannot open a tag, as the person reads it too.
            let line: String = message
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(200)
                .collect();
            let message = crate::provenance::escaped(&line);
            // A failure that is the part's own is a failed attempt (ADR
            // 0042 decision 8): the third stops it.
            let last = parts::own_failure(core, session, &line) && parts::failed(core, session);
            let what = if last {
                format!("failed: {message}. It {}", parts::stop_line())
            } else {
                format!("failed: {message}")
            };
            tasks::tell_coordinator(core, session, &what);
        }
        _ => {}
    }
    if status.is_ended() {
        parts::session_ended(core, session);
    }
    if !(status.is_ended() || *status == AgentStatus::Idle) {
        return;
    }
    // It may have made room for a queued worker, then for a copy made ahead.
    slots::start_queued(core, &project);
    ready::nudge(core, &project);
    // A finished turn may have changed files another worker changed too.
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let (core, session) = (core.clone(), session.clone());
        runtime.spawn(async move { overlap::check(&core, &session).await });
    }
    if *status == AgentStatus::Idle {
        prepare::count_disk(core, session);
    }
    // A finished turn or session may have changed files or spent money.
    let (reviews, task) = {
        let state = state.lock();
        // Its latest item in each repository it works in.
        let mut seen = BTreeSet::new();
        let reviews: Vec<_> = state
            .reviews
            .iter()
            .rev()
            .filter(|r| &r.session == session && seen.insert(r.project.clone()))
            .map(|r| (r.project.clone(), r.id.clone()))
            .collect();
        let task = state
            .tasks
            .iter()
            .find(|t| t.has_session(session))
            .map(|t| t.id.clone());
        (reviews, task)
    };
    for (project, id) in reviews {
        core.emit(ReviewEvent::Changed { project, id });
    }
    if let Some(task) = task {
        core.emit(OrchestrationEvent::Changed { project, task });
    }
}

fn not_found(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("{what} not found"))
}

fn conflict(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

fn forbidden(message: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::Forbidden, message)
}

#[cfg(test)]
mod tests;
