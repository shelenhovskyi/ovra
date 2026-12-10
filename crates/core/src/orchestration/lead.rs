//! The Coordinator leads the work it started
//! (`docs/specs/coordinator-lead.md`): when a task it started settles, it
//! says in the conversation what the task came to, holding the results
//! while other tasks still work, and resumes a lead that failed in passing
//! a few times, with a pause before each try.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::{board, coordinator, review};
use crate::Core;
use crate::agents::plan_wait::RETRY_AFTER_MS;
use crate::protocol::agents::{AgentMessage, AgentStatus, MessageFrom, NotResumed, SessionId};
use crate::protocol::coordinator::{Outcome, ReportItem, Said};
use crate::protocol::orchestration::TaskId;
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::ReviewState;
use crate::untrusted::untrusted;

/// How long a settled task's result waits for the others still working.
const HOLD: Duration = Duration::from_secs(10 * 60);

/// How long a task stays settled before it is looked at: a lead often ends
/// a turn with a message already waiting (a part's note), and works on.
const SETTLE: Duration = Duration::from_millis(1500);

/// The longest outcome text kept, in characters.
const MAX_TEXT: usize = 300;
/// The most characters of a task's answer the conversation shows.
const MAX_ANSWER: usize = 6_000;

/// What the Coordinator holds back and has said; in memory only.
#[derive(Debug, Default)]
pub(super) struct Lead(Mutex<Inner>);

#[derive(Debug, Default)]
struct Inner {
    /// Settled tasks not reported yet, per project.
    held: BTreeMap<ProjectId, Vec<ReportItem>>,
    /// The hold running for a project, by its number.
    timers: BTreeMap<ProjectId, u64>,
    timers_made: u64,
    /// Projects whose digest of quiet reports is due ([`super::reports`]).
    digests: BTreeSet<ProjectId>,
    /// What each task was last reported as, until it works again; an
    /// approval or a question until it settles another way.
    reported: BTreeMap<TaskId, Outcome>,
    /// How often in a row Ovra resumed each task's lead after a failure.
    retried: BTreeMap<TaskId, usize>,
    /// Tasks whose lead Ovra is resuming, by the lead's run that failed: a
    /// look that still finds that run says nothing, a later run's failure
    /// is the second one.
    retrying: BTreeMap<TaskId, u64>,
    /// Parts that asked for review in the turn they are in: its end says so.
    asked: BTreeSet<SessionId>,
    /// Parts the person's answer to their question woke: their turn's end
    /// tells the coordinator, although only Ovra's delivery started it.
    answered: BTreeSet<SessionId>,
    /// Parts Ovra went on with after a restart cut them off: their turn's
    /// end tells the lead, although only Ovra's note started it.
    went_on: BTreeSet<SessionId>,
    /// Leads the person's own words reached (an answer on a card, a line
    /// passed on): the end of their turn is said even while parts work, as
    /// what it made may be for the person (a message to send).
    owe_reply: BTreeSet<SessionId>,
    /// Sessions the Coordinator went on with by itself after a report.
    followed: BTreeSet<SessionId>,
    /// Parts whose lead heard they ended a turn with changes but without
    /// asking for review ([`review_what_parts_left`]).
    unasked: BTreeSet<SessionId>,
    /// Looks not taken yet, per task: a task that just changed may still
    /// be about to work (or be retried), so others' results wait for it.
    pending: BTreeMap<TaskId, u32>,
}

impl Lead {
    fn with<T>(&self, f: impl FnOnce(&mut Inner) -> T) -> T {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// A followed task: its id, project, lead and every session of it.
struct Followed {
    id: TaskId,
    project: ProjectId,
    lead: SessionId,
    sessions: Vec<SessionId>,
    /// Parts being set up, which have no session yet.
    setting_up: bool,
}

/// `session` changed state: looks at its task again, later, as reading
/// its review takes a moment.
pub(super) fn on_status(core: &Core, session: &SessionId) {
    let task = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| t.has_session(session))
        .map(|t| t.id.clone());
    if let Some(task) = task {
        changed(core, &task);
    }
}

/// Something of `task` changed (a session's state, a question on its
/// board): looks at it again.
pub(super) fn changed(core: &Core, task: &TaskId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    core.orchestration_state()
        .lead
        .with(|i| *i.pending.entry(task.clone()).or_default() += 1);
    let (core, task) = (core.downgrade(), task.clone());
    runtime.spawn(async move {
        tokio::time::sleep(SETTLE).await;
        if let Some(core) = core.upgrade() {
            settle(&core, &task).await;
        }
    });
}

/// With "Check in after" set (More settings), asks once in the
/// conversation whether `task` goes on if it still works that many hours
/// after it started. The hours are read when it starts.
pub(super) fn check_in_later(core: &Core, task: &TaskId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let Some(project) = followed(core, task).map(|t| t.project) else {
        return;
    };
    let hours = core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.more.get(&project).and_then(|m| m.check_in_after));
    let Some(hours) = hours else { return };
    let (core, task) = (core.downgrade(), task.clone());
    runtime.spawn(async move {
        tokio::time::sleep(Duration::from_secs(u64::from(hours) * 60 * 60)).await;
        let Some(core) = core.upgrade() else { return };
        let Some(followed) = followed(&core, &task) else {
            return;
        };
        if working(&core, &followed) {
            coordinator::say(
                &core,
                &followed.project,
                Said::CheckIn {
                    task: followed.id,
                    session: followed.lead,
                    hours,
                },
            );
        }
    });
}

/// `task`, if the Coordinator started it.
fn followed(core: &Core, task: &TaskId) -> Option<Followed> {
    let state = core.orchestration_state();
    let state = state.lock();
    let entry = state.tasks.iter().find(|t| &t.id == task)?;
    let started = state.coordinator.get(&entry.project)?.started(task)?;
    let mut sessions = vec![entry.coordinator.clone()];
    sessions.extend(entry.workers.iter().map(|w| w.session.clone()));
    sessions.dedup();
    let (queued, starting) = entry.starting();
    Some(Followed {
        setting_up: queued + starting > 0,
        id: entry.id.clone(),
        project: entry.project.clone(),
        lead: started,
        sessions,
    })
}

fn status(core: &Core, session: &SessionId) -> Option<AgentStatus> {
    core.sessions().find(session, |s| s.status().clone()).ok()
}

fn busy(status: &AgentStatus) -> bool {
    matches!(
        status,
        AgentStatus::Queued | AgentStatus::Preparing | AgentStatus::Starting | AgentStatus::Working
    )
}

/// Whether something of the task waits for the person whatever the rest
/// does: an approval or an open question.
fn asks(core: &Core, task: &Followed) -> Option<(Outcome, Option<String>)> {
    if let Some(question) = board::open_question(core, &task.id) {
        return Some((Outcome::Question, Some(cut(&question))));
    }
    let waits = task
        .sessions
        .iter()
        .any(|s| status(core, s) == Some(AgentStatus::WaitingForApproval));
    waits.then_some((Outcome::Approval, None))
}

/// Whether the task works on and nothing of it waits for the person: a
/// session that waits for the plan's limit to reset goes on by itself.
fn working(core: &Core, task: &Followed) -> bool {
    (task.setting_up || task.sessions.iter().any(|s| super::state::at_work(core, s)))
        && asks(core, task).is_none()
}

/// Whether the task works on for the hold of other tasks' results: also a
/// task that changed and was not looked at yet, and a lead that failed in a
/// way Ovra will retry, or is resuming, until the resumed run starts and its
/// own status says.
fn works_on(core: &Core, task: &Followed) -> bool {
    if working(core, task) {
        return true;
    }
    let lead = &core.orchestration_state().lead;
    if lead.with(|i| i.pending.contains_key(&task.id)) {
        return asks(core, task).is_none();
    }
    let run = core.sessions().find(&task.lead, |s| s.run()).unwrap_or(0);
    let will_retry = match status(core, &task.lead) {
        Some(AgentStatus::Failed { message }) => {
            retryable(message.lines().next().unwrap_or(""))
                && lead.with(|i| tries_left(i, &task.id))
        }
        _ => false,
    };
    (will_retry || lead.with(|i| i.retrying.get(&task.id) == Some(&run)))
        && asks(core, task).is_none()
}

async fn settle(core: &Core, task: &TaskId) {
    let followed = followed(core, task);
    if let Some(task) = &followed {
        look(core, task).await;
    }
    core.orchestration_state().lead.with(|i| {
        if let Some(n) = i.pending.get_mut(task) {
            *n -= 1;
            if *n == 0 {
                i.pending.remove(task);
            }
        }
    });
    let Some(task) = followed else {
        return;
    };
    // Whatever came of it, held results go once nothing works any more (a
    // person's Stop of the last working task, too).
    let held = core
        .orchestration_state()
        .lead
        .with(|i| i.held.get(&task.project).is_some_and(|h| !h.is_empty()));
    if held && still_working(core, &task.project).is_empty() {
        flush(core, &task.project, Vec::new());
    }
}

/// Holds what the settled `task` came to, or forgets its last result when
/// it works again.
async fn look(core: &Core, task: &Followed) {
    let lead = &core.orchestration_state().lead;
    if replied(core, task) {
        return;
    }
    if working(core, task) {
        // Its earlier result no longer holds. What needs the person is
        // remembered: a task that wants one approval after another says so
        // once, not after each one (the rows of what waits show it now).
        lead.with(|i| {
            if !matches!(
                i.reported.get(&task.id),
                Some(Outcome::Approval | Outcome::Question)
            ) {
                i.reported.remove(&task.id);
            }
            if let Some(held) = i.held.get_mut(&task.project) {
                held.retain(|item| item.task != task.id);
            }
        });
        return;
    }
    let Some((outcome, text)) = outcome(core, task).await else {
        return;
    };
    // The report of the settled task carries the lead's reply.
    lead.with(|i| {
        i.owe_reply.remove(&task.lead);
        // Past the failure: a later one gets its tries again.
        if !matches!(outcome, Outcome::Failed { .. }) {
            i.retried.remove(&task.id);
        }
    });
    let kept = match &outcome {
        Outcome::Done {
            decided: Some(ReviewState::Approved),
        } => {
            let mut kept: Vec<String> = Vec::new();
            for session in &task.sessions {
                for file in review::kept_files(core, session) {
                    if !kept.contains(&file) {
                        kept.push(file);
                    }
                }
            }
            kept
        }
        _ => Vec::new(),
    };
    let by_you = matches!(outcome, Outcome::Done { decided: Some(_) }) && !auto_kept(core, task);
    // A task that changed nothing answered a question or looked something
    // up: its answer belongs in the conversation, whole.
    let answer = match outcome {
        Outcome::Done { decided: None } => last_message(core, &task.lead).map(|t| answer_text(&t)),
        _ => None,
    };
    let item = ReportItem {
        task: task.id.clone(),
        session: task.lead.clone(),
        outcome,
        text,
        kept,
        by_you,
        answer,
    };
    let needs_person = matches!(
        item.outcome,
        Outcome::Review | Outcome::Approval | Outcome::Question
    );
    let new = lead.with(|i| {
        if i.reported.get(&task.id) == Some(&item.outcome) {
            return false;
        }
        i.reported.insert(task.id.clone(), item.outcome.clone());
        let held = i.held.entry(task.project.clone()).or_default();
        held.retain(|h| h.task != task.id);
        held.push(item);
        true
    });
    if !new {
        return;
    }
    let working = still_working(core, &task.project);
    if needs_person && !working.is_empty() {
        // What needs the person never waits for the others (owner,
        // 2026-12-10): it goes now, with whatever else was held.
        flush(core, &task.project, working);
    } else if !working.is_empty() {
        hold(core, &task.project);
    }
}

/// Says the lead's reply to the person's words at once when its turn
/// ended while `task`'s parts still work, so nothing it made for them
/// waits on the parts (or is lost). `false` when there is none to say.
fn replied(core: &Core, task: &Followed) -> bool {
    let lead = &core.orchestration_state().lead;
    let idle =
        status(core, &task.lead).is_some_and(|s| !busy(&s) && s != AgentStatus::WaitingForApproval);
    if !idle || !working(core, task) || !lead.with(|i| i.owe_reply.contains(&task.lead)) {
        return false;
    }
    let Some(said) = last_message(core, &task.lead) else {
        return false;
    };
    lead.with(|i| i.owe_reply.remove(&task.lead));
    let item = ReportItem {
        task: task.id.clone(),
        session: task.lead.clone(),
        outcome: Outcome::Replied,
        text: Some(outcome_text(&said)),
        kept: Vec::new(),
        by_you: false,
        answer: Some(answer_text(&said)),
    };
    lead.with(|i| {
        let held = i.held.entry(task.project.clone()).or_default();
        held.retain(|h| h.task != task.id);
        held.push(item);
    });
    flush(core, &task.project, still_working(core, &task.project));
    true
}

/// The person's own words reached `session`: when it is a task's lead,
/// the end of its turn is said even while the task's parts work.
pub(super) fn owes_reply(core: &Core, session: &SessionId) {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.owe_reply.insert(session.clone()));
}

/// What the settled `task` came to, or `None` when there is nothing to say
/// (a person's Stop, or Ovra resumed its failed lead).
async fn outcome(core: &Core, task: &Followed) -> Option<(Outcome, Option<String>)> {
    if let Some(asked) = asks(core, task) {
        return Some(asked);
    }
    match status(core, &task.lead)? {
        AgentStatus::Stopped => None,
        AgentStatus::Failed { message } => {
            let line: String = message
                .lines()
                .next()
                .unwrap_or("")
                .chars()
                .take(200)
                .collect();
            let lead = &core.orchestration_state().lead;
            let run = core.sessions().find(&task.lead, |s| s.run()).unwrap_or(0);
            // Decided under one lock: a look at the task meanwhile sees the
            // retry under way and says nothing, until the resumed run ends.
            let (retry, busy) = lead.with(|i| {
                match i.retrying.get(&task.id) {
                    Some(failed) if *failed == run => return (None, true),
                    Some(_) => {
                        i.retrying.remove(&task.id);
                    }
                    None => {}
                }
                let retry = (retryable(&line) && tries_left(i, &task.id)).then(|| {
                    let tried = i.retried.entry(task.id.clone()).or_default();
                    *tried += 1;
                    i.retrying.insert(task.id.clone(), run);
                    RETRY_AFTER_MS[*tried - 1]
                });
                (retry, false)
            });
            if busy {
                return None;
            }
            if let Some(wait) = retry {
                // A busy service needs a moment: each try waits longer.
                tokio::time::sleep(Duration::from_millis(wait)).await;
                let same = core.sessions().find(&task.lead, |s| {
                    s.run() == run && matches!(s.status(), AgentStatus::Failed { .. })
                });
                // The person stopped it, or wrote to it, meanwhile.
                if same != Ok(true) {
                    lead.with(|i| i.retrying.remove(&task.id));
                    return None;
                }
                if resume(core, &task.lead, &line).await {
                    return None;
                }
                lead.with(|i| {
                    i.retrying.remove(&task.id);
                });
            }
            let retried = lead.with(|i| i.retried.contains_key(&task.id));
            Some((
                Outcome::Failed {
                    message: line,
                    retried,
                },
                None,
            ))
        }
        _ => {
            let mut review_wait = false;
            for session in &task.sessions {
                review_wait |= review::waits_for_review(core, session).await;
            }
            let said = last_words(core, &task.lead);
            if review_wait {
                let text = said.or_else(|| summaries(core, task));
                Some((Outcome::Review, text))
            } else {
                let decided = decided(core, task);
                Some((Outcome::Done { decided }, said))
            }
        }
    }
}

/// What the person did with the changes of a task that waits for nothing,
/// by its sessions' newest review items, in the order the task list takes
/// them (`ui/src/home/cards.ts`): an open item without changes counts as
/// none, a partly kept one as kept.
fn decided(core: &Core, task: &Followed) -> Option<ReviewState> {
    let state = core.orchestration_state();
    let state = state.lock();
    let newest: Vec<ReviewState> = task
        .sessions
        .iter()
        .filter_map(|s| state.reviews.iter().rfind(|r| &r.session == s))
        .map(|r| match r.state {
            ReviewState::PartlyApproved => ReviewState::Approved,
            other => other,
        })
        .collect();
    [
        ReviewState::Published,
        ReviewState::Approved,
        ReviewState::Rejected,
    ]
    .into_iter()
    .find(|s| newest.contains(s))
}

/// Whether Ovra kept any of the task's newest review items itself.
fn auto_kept(core: &Core, task: &Followed) -> bool {
    let state = core.orchestration_state();
    let state = state.lock();
    task.sessions
        .iter()
        .filter_map(|s| state.reviews.iter().rfind(|r| &r.session == s))
        .any(|r| r.auto_kept)
}

/// The part `worker` asked for review in the turn it is in.
pub(super) fn asked_in_turn(core: &Core, worker: &SessionId) {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.asked.insert(worker.clone()));
}

/// Whether the part `worker` asked for review in the turn that just ended.
pub(super) fn take_asked(core: &Core, worker: &SessionId) -> bool {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.asked.remove(worker))
}

/// The person's answer to the part `worker`'s question woke it.
pub(super) fn woken_by_answer(core: &Core, worker: &SessionId) {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.answered.insert(worker.clone()));
}

/// Ovra went on with `worker` after a restart ([`super::restart`]).
pub(super) fn went_on_after_restart(core: &Core, worker: &SessionId) {
    core.orchestration_state()
        .lead
        .with(|l| l.went_on.insert(worker.clone()));
}

/// Whether Ovra went on with `worker` after a restart since its last turn.
pub(super) fn take_went_on(core: &Core, worker: &SessionId) -> bool {
    core.orchestration_state()
        .lead
        .with(|l| l.went_on.remove(worker))
}

/// Whether the person's answer started the part `worker`'s turn that just ended.
pub(super) fn take_answered(core: &Core, worker: &SessionId) -> bool {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.answered.remove(worker))
}

/// Whether Ovra may resume `task`'s lead after one more passing failure.
fn tries_left(i: &Inner, task: &TaskId) -> bool {
    i.retried.get(task).copied().unwrap_or(0) < RETRY_AFTER_MS.len()
}

/// Whether a failure may go away when the lead goes on.
fn retryable(line: &str) -> bool {
    crate::agents::plan_wait::passing_failure(line)
}

/// Resumes the failed `lead` with Ovra's note; `false` if it could not.
async fn resume(core: &Core, lead: &SessionId, line: &str) -> bool {
    let note = format!(
        "Ovra: your last turn failed. Go on with the task from where it stopped. The \
         error, as the runtime reported it: {}",
        crate::untrusted::untrusted("failure", line)
    );
    let parts = vec![(note, MessageFrom::Ovra)];
    review::continue_session(core, lead, parts).await.is_ok()
}

/// The tasks of `project` the Coordinator started that still work, by
/// their leads.
fn still_working(core: &Core, project: &ProjectId) -> Vec<SessionId> {
    let tasks: Vec<TaskId> = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .coordinator
            .get(project)
            .map(coordinator::Log::started_tasks)
            .unwrap_or_default()
    };
    tasks
        .iter()
        .filter_map(|t| followed(core, t))
        .filter(|t| works_on(core, t))
        .map(|t| t.lead)
        .collect()
}

/// Holds `project`'s results for [`HOLD`] unless a hold already runs.
fn hold(core: &Core, project: &ProjectId) {
    let lead = &core.orchestration_state().lead;
    let Some(number) = lead.with(|i| {
        if i.timers.contains_key(project) {
            return None;
        }
        i.timers_made += 1;
        i.timers.insert(project.clone(), i.timers_made);
        Some(i.timers_made)
    }) else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (weak, project) = (core.downgrade(), project.clone());
    runtime.spawn(async move {
        tokio::time::sleep(HOLD).await;
        let Some(core) = weak.upgrade() else { return };
        let ours = core
            .orchestration_state()
            .lead
            .with(|i| i.timers.get(&project) == Some(&number));
        if ours {
            let working = still_working(&core, &project);
            flush(&core, &project, working);
        }
    });
}

/// Says what `project` held, with the tasks still `working`.
fn flush(core: &Core, project: &ProjectId, mut working: Vec<SessionId>) {
    let items = core.orchestration_state().lead.with(|i| {
        i.timers.remove(project);
        i.held.remove(project).unwrap_or_default()
    });
    if items.is_empty() {
        return;
    }
    // A task the report names (a lead that answered the person while its
    // parts work) is not named again as still working: one task, one line.
    working.retain(|s| !items.iter().any(|i| &i.session == s));
    // A task that came to something other than a wait may be news to act
    // on: the Coordinator decides whether to go on or say a word.
    let settled = items
        .iter()
        .any(|i| !matches!(i.outcome, Outcome::Approval | Outcome::Question));
    let quiet = super::reports::waits(core, project, &items);
    coordinator::say(
        core,
        project,
        Said::Report {
            items,
            working,
            quiet,
        },
    );
    if settled {
        super::follow::after_report(core, project);
    }
}

/// Marks `project`'s digest as due; `false` when it already was.
pub(super) fn arm_digest(core: &Core, project: &ProjectId) -> bool {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.digests.insert(project.clone()))
}

pub(super) fn disarm_digest(core: &Core, project: &ProjectId) {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.digests.remove(project));
}

/// Whether the Coordinator may go on with the failed `session` by itself:
/// once per session, so a task that keeps failing waits for the person.
pub(super) fn went_on_by_itself(lead: &Lead, session: &SessionId) -> bool {
    lead.with(|i| i.followed.insert(session.clone()))
}

/// What the lead said last in its latest turn, as the outcome: the
/// "Done:" and "Left:" lines when it wrote them (agents/roles/task.md),
/// else its first sentences.
fn last_words(core: &Core, lead: &SessionId) -> Option<String> {
    last_message(core, lead).map(|text| outcome_text(&text))
}

/// The lead's last message of its latest turn, as it wrote it.
pub(super) fn last_message(core: &Core, lead: &SessionId) -> Option<String> {
    let transcript = core.sessions().find(lead, |s| s.transcript()).ok()?;
    transcript
        .iter()
        .rev()
        .take_while(|m| !matches!(m, AgentMessage::UserText { .. }))
        .find_map(|m| match m {
            AgentMessage::AssistantText {
                text, parent: None, ..
            } if !text.trim().is_empty() => Some(text.clone()),
            _ => None,
        })
}

/// `text` as the answer shown in the conversation: trimmed, without
/// Ovra's ids in brackets, at most [`MAX_ANSWER`] characters.
fn answer_text(text: &str) -> String {
    let text = without_ids(text.trim());
    match text.char_indices().nth(MAX_ANSWER) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text,
    }
}

/// The summaries the task's parts asked for review with.
fn summaries(core: &Core, task: &Followed) -> Option<String> {
    let said: Vec<String> = task
        .sessions
        .iter()
        .filter_map(|s| review::of_session(core, s).and_then(|r| r.summary))
        .map(|s| outcome_text(&s))
        .collect();
    (!said.is_empty()).then(|| cut(&said.join(" ")))
}

/// `text` as one short outcome: its `Done:` line (and `Left:` unless
/// "Nothing"), or the first three sentences of its first paragraph of prose.
/// The outcome is shown as one line: Markdown headings, tables, lists and
/// code blocks are left out, and so are Ovra's own ids in brackets ("(r9)",
/// "(b4 on the board)"), which mean nothing to the person.
fn outcome_text(text: &str) -> String {
    let line = |name: &str| {
        text.lines()
            .map(str::trim)
            .find_map(|l| l.strip_prefix(name).map(str::trim))
            .filter(|l| !l.is_empty())
    };
    if let Some(done) = line("Done:") {
        let left =
            line("Left:").filter(|l| !l.trim_end_matches('.').eq_ignore_ascii_case("nothing"));
        return cut(&without_ids(&match left {
            Some(left) => format!("{done} Left: {left}"),
            None => done.to_owned(),
        }));
    }
    let flat = without_ids(&first_paragraph(text));
    let mut end = flat.len();
    let mut sentences = 0;
    for (at, c) in flat.char_indices() {
        if matches!(c, '.' | '!' | '?') && flat[at + 1..].starts_with(' ') {
            sentences += 1;
            if sentences == 3 {
                end = at + 1;
                break;
            }
        }
    }
    cut(&flat[..end])
}

/// The first run of prose lines of `text`, on one line: what comes before a
/// blank line or a Markdown block (heading, table, list, quote, code). A
/// text without prose gives its first list item.
fn first_paragraph(text: &str) -> String {
    fn item(l: &str) -> Option<&str> {
        l.strip_prefix("- ").or_else(|| l.strip_prefix("* "))
    }
    let block = |l: &str| {
        l.starts_with('#') || l.starts_with('|') || l.starts_with('>') || item(l).is_some()
    };
    let mut fenced = false;
    let mut out: Vec<&str> = Vec::new();
    let mut first_item = None;
    for l in text.lines().map(str::trim) {
        if l.starts_with("```") {
            fenced = !fenced;
            if !out.is_empty() {
                break;
            }
            continue;
        }
        if fenced {
            continue;
        }
        if l.is_empty() || block(l) {
            if first_item.is_none() {
                first_item = item(l);
            }
            if !out.is_empty() {
                break;
            }
            continue;
        }
        out.push(l);
    }
    let text = if out.is_empty() {
        first_item.unwrap_or_default().to_owned()
    } else {
        out.join(" ")
    };
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `text` without Ovra's ids in brackets: "(r9)", "(r9, r10)", "(b4 on the board)".
fn without_ids(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('(') {
        let (before, from) = rest.split_at(at);
        let close = from.find(')');
        let inner = close.map(|c| &from[1..c]);
        let id = inner.is_some_and(|i| {
            i.strip_suffix(" on the board")
                .unwrap_or(i)
                .split(", ")
                .all(|word| {
                    let mut chars = word.chars();
                    matches!(chars.next(), Some('r' | 'b'))
                        && word.len() > 1
                        && chars.all(|c| c.is_ascii_digit())
                })
        });
        if let (true, Some(c)) = (id, close) {
            out.push_str(before.trim_end());
            rest = &from[c + 1..];
        } else {
            out.push_str(&rest[..=at]);
            rest = &from[1..];
        }
    }
    out.push_str(rest);
    out
}

/// At most [`MAX_TEXT`] characters, on one line.
fn cut(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(MAX_TEXT) {
        Some((at, _)) => format!("{}…", flat[..at].trim_end()),
        None => flat,
    }
}

/// A one-line view of each followed task of `project` for the
/// Coordinator's facts: label, state and last words.
/// Whether a task started from `project`'s conversation still works.
pub(super) fn any_working(core: &Core, project: &ProjectId) -> bool {
    let tasks: Vec<TaskId> = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .coordinator
            .get(project)
            .map(coordinator::Log::started_since_fresh)
            .unwrap_or_default()
    };
    tasks
        .into_iter()
        .filter_map(|t| followed(core, &t))
        .any(|t| working(core, &t))
}

pub(super) fn facts(core: &Core, project: &ProjectId) -> Vec<(TaskId, String)> {
    let tasks: Vec<TaskId> = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .coordinator
            .get(project)
            .map(coordinator::Log::started_since_fresh)
            .unwrap_or_default()
    };
    let reported = core.orchestration_state().lead.with(|i| i.reported.clone());
    tasks
        .into_iter()
        .filter_map(|t| followed(core, &t))
        .map(|t| {
            let state = if working(core, &t) {
                "working".to_owned()
            } else if let Some((outcome, text)) = asks(core, &t) {
                words(&outcome, text.as_deref())
            } else {
                match (reported.get(&t.id), status(core, &t.lead)) {
                    (_, Some(AgentStatus::Stopped)) => "stopped by the person".to_owned(),
                    (Some(outcome), _) => words(outcome, None),
                    (None, _) => "finished its turn".to_owned(),
                }
            };
            let said = last_words(core, &t.lead)
                .map(|s| format!("; its last words: {}", untrusted("agent", &s)))
                .unwrap_or_default();
            (t.id, format!("{state}{said}"))
        })
        .collect()
}

pub(super) fn words(outcome: &Outcome, text: Option<&str>) -> String {
    match outcome {
        Outcome::Done { .. } => "done".to_owned(),
        Outcome::Replied => "answered the person's words while its parts still work".to_owned(),
        Outcome::Review => "needs the person: its changes wait for Keep or Discard".to_owned(),
        Outcome::Approval => "needs the person: waits for an approval".to_owned(),
        Outcome::Question => match text {
            Some(text) => format!("needs the person: asks {}", untrusted("agent", text)),
            None => "needs the person: asks a question".to_owned(),
        },
        Outcome::Failed { message, .. } => format!("failed: {}", untrusted("failure", message)),
    }
}

/// The lead of `task` if it is one the Coordinator started, with its
/// project.
pub(super) fn lead_of(core: &Core, task: &TaskId) -> Option<(ProjectId, SessionId)> {
    followed(core, task).map(|t| (t.project, t.lead))
}

/// [`lead_of`], unless it ended: the person stopped it (only they go on
/// with it), or it failed (going on with it is `RESUME`, at the task's
/// own level).
pub(super) fn pass_target(core: &Core, task: &TaskId) -> Option<SessionId> {
    let (_, lead) = lead_of(core, task)?;
    status(core, &lead)
        .is_some_and(|s| !s.is_ended())
        .then_some(lead)
}

/// The task of the part `session` and the part itself, when the
/// Coordinator started that task, neither the task nor its lead ended and
/// the part has not ended either (ADR 0025): a message that answers what
/// the part asked goes to it, not to its lead. An ended part goes on only
/// through `RESUME`, with its checks.
pub(super) fn part_target(core: &Core, session: &SessionId) -> Option<(TaskId, SessionId)> {
    let task = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .tasks
            .iter()
            .find(|t| t.has_session(session) && !t.ended && !t.cleaned.contains(session))
            .map(|t| t.id.clone())?
    };
    pass_target(core, &task)?;
    status(core, session)
        .is_some_and(|s| !s.is_ended())
        .then(|| (task, session.clone()))
}

/// Passes the person's `text` on, unchanged and as theirs, to `lead` (a
/// task's lead or one of its parts that has not ended): now if it is
/// idle, after its turn if it works.
pub(super) fn pass_on(
    core: &Core,
    lead: &SessionId,
    text: String,
    note: Option<String>,
) -> super::Result<()> {
    // The Coordinator's note goes first, in Ovra's words; the person's own
    // words follow unchanged.
    let parts = note
        .map(|note| (note, MessageFrom::Ovra))
        .into_iter()
        .chain([(text, MessageFrom::Person)])
        .collect();
    crate::agents::queue_parts(&core.agents_ctx(), lead, parts)?;
    owes_reply(core, lead);
    Ok(())
}

/// What a session the person asks to go on with is told, in Ovra's words:
/// the first line is the one the person reads in the transcript.
pub(super) const GO_ON_NOTE: &str = "The person asked the Coordinator to go on with this work.\n\
     Continue the task where it stopped: check what is already done first, and do not redo it.";

/// What came of the person's ask to go on with stopped work.
#[derive(Debug, Default)]
pub(super) struct GoneOn {
    /// Sessions that continued their own conversation.
    pub(super) resumed: Vec<SessionId>,
    /// Sessions that could not, with why.
    pub(super) left: Vec<NotResumed>,
    /// Tasks of one agent whose copy is gone (stopped with no changes, so
    /// Ovra removed it): each starts again as one agent in a new copy, from
    /// what the person first asked of it.
    pub(super) anew: Vec<Again>,
}

/// A stopped one-agent task to start again: what the person first asked,
/// and how it ran.
#[derive(Debug)]
pub(super) struct Again {
    pub(super) session: SessionId,
    pub(super) prompt: String,
    pub(super) agent: crate::protocol::agents::AgentKind,
    pub(super) levels: crate::protocol::levels::TaskLevels,
    pub(super) access: AccessLevel,
}

/// The person asked the Coordinator, in `text`, to go on with `asked`.
/// Each ended session of them continues its own conversation, copy,
/// account, rules and access level (`agents::resume`), a task's lead
/// before its parts; a lead brings its task's ended parts along. A
/// one-agent task whose copy is gone starts again from its first ask,
/// once, at its own level (owner, 2026-12-05, ADR 0032: the person gave
/// the task that level, so going on with it raises nothing). Every session
/// named that does not go on is in `left`, with why.
pub(super) async fn resume_asked(
    core: &Core,
    asked: &[SessionId],
    text: &str,
    note: &str,
) -> GoneOn {
    let mut leads = Vec::new();
    let mut parts = Vec::new();
    let mut gone = Vec::new();
    let mut out = GoneOn::default();
    let leave = |out: &mut GoneOn, session: &SessionId, reason: &str| {
        if !out.left.iter().any(|l| &l.session == session) {
            out.left.push(NotResumed {
                session: session.clone(),
                reason: reason.to_owned(),
            });
        }
    };
    {
        let state = core.orchestration_state();
        let state = state.lock();
        for session in asked {
            match state.tasks.iter().find(|t| t.has_session(session)) {
                Some(task) if task.cleaned.contains(session) => {
                    // A one-agent task: its one worker is the task.
                    if task.workers.len() == 1 && task.workers[0].session == task.coordinator {
                        gone.push(session.clone());
                    } else {
                        leave(
                            &mut out,
                            session,
                            "its copy was removed; its task can hand the work out again",
                        );
                    }
                }
                Some(task) if &task.coordinator == session => {
                    leads.push(session.clone());
                    parts.extend(
                        task.workers
                            .iter()
                            .filter(|w| !task.cleaned.contains(&w.session))
                            .map(|w| w.session.clone()),
                    );
                }
                Some(_) => parts.push(session.clone()),
                None => leads.push(session.clone()),
            }
        }
    }
    let project_level = |session: &SessionId| {
        let project = core.sessions().find(session, |s| s.info().project).ok()?;
        let policy = core.project_store().policy(&project).ok()?;
        Some(crate::policy::access::level(&policy))
    };
    // Why `session` may not go on now; `None` when it may.
    let refused = |session: &SessionId, named: bool| -> Option<&'static str> {
        // In doubt, nothing goes on.
        let Ok((status, access)) = core
            .sessions()
            .find(session, |s| (s.status().clone(), s.info().access))
        else {
            return Some("Ovra no longer knows it");
        };
        if !status.is_ended() {
            // A part that works on is not news when its lead was named.
            return named.then_some("it has not stopped");
        }
        let Some(level) = access.or_else(|| project_level(session)) else {
            return Some("Ovra could not tell its access level");
        };
        // A level this core never gives (outside the sandbox on a remote
        // machine) stays with the person.
        crate::policy::access::check(Some(core), level).err().map(
            |_| "this machine no longer gives its access level; open it to continue it yourself",
        )
    };
    let mut seen = BTreeSet::new();
    for session in gone {
        if !seen.insert(session.clone()) {
            continue;
        }
        if started_again(core, &session) {
            leave(
                &mut out,
                &session,
                "it was already started again as a new task",
            );
            continue;
        }
        if let Some(why) = refused(&session, true) {
            leave(&mut out, &session, why);
            continue;
        }
        let level = core
            .sessions()
            .find(&session, |s| s.info().access)
            .ok()
            .flatten()
            .or_else(|| project_level(&session))
            .unwrap_or(AccessLevel::AskFirst);
        match again(core, &session, level) {
            Some(again) => out.anew.push(again),
            None => leave(
                &mut out,
                &session,
                "its copy was removed when it stopped, and Ovra does not know what it was asked",
            ),
        }
    }
    for (session, named) in leads
        .into_iter()
        .map(|s| (s, true))
        .chain(parts.into_iter().map(|s| {
            let named = asked.contains(&s);
            (s, named)
        }))
    {
        if !seen.insert(session.clone()) {
            continue;
        }
        if let Some(why) = refused(&session, named) {
            if named || core.sessions().find(&session, |s| s.status().is_ended()) == Ok(true) {
                leave(&mut out, &session, why);
            }
            continue;
        }
        if core.sessions().find(&session, |s| s.status().is_ended()) != Ok(true) {
            continue;
        }
        let mut note = vec![(note.to_owned(), MessageFrom::Ovra)];
        if !text.is_empty() {
            note.push((text.to_owned(), MessageFrom::Person));
        }
        match review::continue_session(core, &session, note).await {
            Ok(()) => out.resumed.push(session),
            Err(error) => leave(&mut out, &session, &error.message),
        }
    }
    out
}

/// What a task stopped by "Stop all" is told when the person takes the
/// stop back.
const STOP_TAKEN_BACK: &str = "The person stopped this work and took the stop back.\n\
     Continue the task where it stopped: check what is already done first, and do not redo it.";

/// The person took back their stop of `asked` (the Undo of "Stop all"):
/// each goes on as `RESUME` goes on with it. A one-agent task whose copy
/// went with the stop does not start anew here; it is left, with why.
pub(crate) async fn go_on_stopped(
    core: &Core,
    asked: &[SessionId],
) -> (Vec<SessionId>, Vec<NotResumed>) {
    let mut gone_on = resume_asked(core, asked, "", STOP_TAKEN_BACK).await;
    for again in gone_on.anew {
        gone_on.left.push(NotResumed {
            session: again.session,
            reason: "its copy was removed when it stopped; Start again starts it anew".into(),
        });
    }
    (gone_on.resumed, gone_on.left)
}

/// Whether the one-agent task of `session` was started again as a new
/// task, as its project's conversation says.
fn started_again(core: &Core, session: &SessionId) -> bool {
    let Ok(project) = core.sessions().find(session, |s| s.info().project) else {
        return false;
    };
    let state = core.orchestration_state();
    let state = state.lock();
    state
        .coordinator
        .get(&project)
        .is_some_and(|log| log.started_again(session))
}

/// `session` as a new task: the person's first message to it, with its
/// agent, model and access level.
fn again(core: &Core, session: &SessionId, access: AccessLevel) -> Option<Again> {
    let (info, prompt) = core
        .sessions()
        .find(session, |s| {
            let prompt = s.first_message(|m| match m {
                AgentMessage::UserText {
                    text,
                    from: MessageFrom::Person,
                    ..
                } if !text.trim().is_empty() => Some(text.clone()),
                _ => None,
            });
            (s.info(), prompt)
        })
        .ok()?;
    let prompt = prompt?;
    let levels = crate::protocol::levels::TaskLevels {
        fixed: crate::agents::level_of(&info),
        ..Default::default()
    };
    Some(Again {
        session: session.clone(),
        prompt,
        agent: info.agent,
        levels,
        access,
    })
}

/// Whether its lead stopped the part `worker` itself and nobody stopped it
/// since (`agents::stop_by_lead`): the stop is no news to the lead.
pub(super) fn stopped_by_lead(core: &Core, worker: &SessionId) -> bool {
    core.sessions()
        .find(worker, |s| s.stopped_by_lead())
        .unwrap_or(false)
}

/// Whether the lead's `send_message` can go on with its part `worker`
/// that ended: it failed, or its lead stopped it and nobody else since;
/// its agent told how to resume it, Ovra is not starting it again at a new
/// level, and its copy is not removed. One the person stopped stays
/// stopped. The session is read in one look, with the stop it was made by;
/// `agents::resume` checks the copy again as it restarts it.
pub(super) fn resumable(core: &Core, worker: &SessionId) -> bool {
    let can = core
        .sessions()
        .find(worker, |s| {
            let by = match s.status() {
                AgentStatus::Failed { .. } => true,
                AgentStatus::Stopped => s.stopped_by_lead(),
                _ => false,
            };
            by && s.agent_session().is_some() && !s.relaunching()
        })
        .unwrap_or(false);
    can && !super::tasks::cleaned(core, worker)
}

/// The part `worker` ended a turn without asking for review, and its lead
/// is told so.
pub(super) fn ended_unasked(core: &Core, worker: &SessionId) {
    let lead = &core.orchestration_state().lead;
    lead.with(|i| i.unasked.insert(worker.clone()));
}

/// The task lead `lead` ended its turn after it heard that a part ended its
/// own without asking for review, and did not ask for it either: each such
/// part that still stands still with changes in its copy is asked for
/// review on its behalf, with its own last words as the summary, so the
/// task's Keep (or Ovra's, ADR 0028) is not left waiting on a step only an
/// agent forgot (agents/roles/coordinator.md asks the lead to do it). A
/// part that waits on the person's answer stays as it is.
pub(super) fn review_what_parts_left(core: &Core, lead: &SessionId) {
    let Ok(task) = super::tasks::of_coordinator(core, lead) else {
        return;
    };
    if task.solo || !idle(core, lead) {
        return;
    }
    let told = &core.orchestration_state().lead;
    for worker in &task.workers {
        let session = worker.session.clone();
        if !told.with(|i| i.unasked.remove(&session)) {
            continue;
        }
        let waits = !super::tasks::asks_person_of(core, &session).is_empty();
        let unasked = review::of_session(core, &session)
            .is_some_and(|e| e.state == ReviewState::Open && !e.requested);
        if waits || !unasked || !idle(core, &session) {
            continue;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let core = core.clone();
        runtime.spawn(async move {
            let Some(entry) = review::of_session(&core, &session) else {
                return;
            };
            let by_agent = review::item(&core, &entry).await.is_ok_and(|item| {
                item.files
                    .iter()
                    .any(|f| f.by != crate::protocol::review::ChangedBy::Outside)
            });
            if !by_agent {
                return;
            }
            let summary = last_words(&core, &session)
                .unwrap_or_else(|| "The part ended its turn without a summary.".to_owned());
            if let Ok(entry) = review::request(&core, &session, summary, None) {
                super::check::start(&core, &entry).await;
                super::auto_keep::consider(&core, &session);
            }
        });
    }
}

/// Whether `session` stands still: its turn ended and it was not stopped.
fn idle(core: &Core, session: &SessionId) -> bool {
    core.sessions()
        .find(session, |s| *s.status() == AgentStatus::Idle && !s.busy())
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::{outcome_text, retryable};

    #[test]
    fn the_outcome_is_the_done_line_or_the_first_sentences() {
        assert_eq!(
            outcome_text(
                "I read it.\n\nDone: added the switch.\nChecked: tests pass.\nLeft: Nothing."
            ),
            "added the switch."
        );
        assert_eq!(
            outcome_text("Done: added it\nLeft: the icons"),
            "added it Left: the icons"
        );
        assert_eq!(
            outcome_text("One. Two!  Three? Four. Five."),
            "One. Two! Three?"
        );
        assert_eq!(outcome_text("x".repeat(400).as_str()).chars().count(), 301);
    }

    #[test]
    fn the_outcome_leaves_out_markdown_blocks_and_ovras_ids() {
        assert_eq!(
            outcome_text(
                "## Status\nAll three parts are done (r9, r10). You kept text (r9) and time.\n\
                 Cart waits as `r11`.\n\n## Needs you\n| Worker | Review |\n|---|---|\n| cart | r11 |"
            ),
            "All three parts are done. You kept text and time. Cart waits as `r11`."
        );
        assert_eq!(
            outcome_text("Done: asked about the discount (b4 on the board) (see notes)."),
            "asked about the discount (see notes)."
        );
        assert_eq!(outcome_text("- Did X\n- Did Y"), "Did X");
        assert_eq!(
            outcome_text("```\nlet a = 1;\n```\nIt builds."),
            "It builds."
        );
        assert_eq!(outcome_text("Left (r2 open"), "Left (r2 open");
    }

    #[test]
    fn only_failures_that_pass_by_themselves_are_retried() {
        assert!(retryable("API Error: 529 Overloaded"));
        assert!(!retryable("Not logged in · Please run /login"));
        assert!(!retryable("You've hit your usage limit"));
        assert!(retryable("Request timed out"));
        assert!(!retryable("API Error: 429 rate limit"));
        assert!(!retryable("Prompt is too long"));
        assert!(!retryable("Operation not permitted"));
        assert!(retryable("API Error: Connection error."));
        assert!(!retryable("network access denied by the sandbox"));
        assert!(!retryable("request 7f529a failed: invalid model"));
        assert!(!retryable(
            "API Error: 503 authentication service unavailable"
        ));
        assert!(!retryable("Credit balance is too low"));
        assert!(!retryable("API Error: 500 billing"));
    }
}
