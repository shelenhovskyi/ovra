//! Check before Keep (ADR 0033, `docs/specs/coordinator-setup.md`): when
//! a task's part asks for review and the project's "Checks before Keep"
//! step names a template, its agent reads the part's own copy as a second
//! opinion does (`docs/specs/second-opinion.md`: a research session,
//! read-only, no web). Keep waits for it, the person's and Ovra's; Ovra
//! keeps the changes by itself only once it found nothing in these very
//! files. Anything else goes to the task's lead and holds the item for the
//! person. The project's Pace skips it in Lite and Economy and runs Ovra's
//! own check in Max and Ultra when the step names no template.

use super::{auto_keep, board, results, review};
use crate::Core;
use crate::agents::NewSession;
use crate::protocol::agents::{AgentStatus, MessageFrom, SessionId, SessionMode};
use crate::protocol::projects::ProjectId;
use crate::protocol::review::{ReviewEvent, ReviewId, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};

/// The longest answer the lead gets, in characters.
const MAX_ANSWER: usize = 4000;

/// The most changed files the checker is told of.
const MAX_FILES: usize = 100;

/// The answer that says it found nothing.
const NONE: &str = "No problems found";

/// A check that runs, or starts.
#[derive(Debug, Clone)]
pub(super) struct Running {
    /// Which start made it: a launch that returns after its claim went
    /// stops what it launched.
    claim: u64,
    /// The checker's session; `None` while it starts.
    session: Option<SessionId>,
    /// The part it reads, and its project.
    part: SessionId,
    project: ProjectId,
    template: String,
    /// The item's files as the check read them ([`review::listed`]).
    files: Option<String>,
    /// Its turn ended; it holds the item until its answer is recorded.
    finishing: bool,
}

/// How a check ended, on which files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Checked {
    found: Found,
    files: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Found {
    Nothing,
    /// Problems, or it could not finish: the person decides.
    Problems,
    /// It could not run, for this reason; tried again at the next look,
    /// and the lead hears a new reason only.
    Refused(String),
}

/// What the check before Keep says of an item's files now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Gate {
    /// The project sets none.
    NotSet,
    /// It found nothing in these very files.
    Passed,
    /// It runs, or waits for a research place.
    Waits,
    /// It found problems, or could not run.
    Held,
}

/// The gate for `entry`'s `files` ([`review::listed`]'s fingerprint),
/// starting a check when none judged these files and none runs.
pub(super) async fn gate(core: &Core, entry: &review::Entry, files: Option<&String>) -> Gate {
    let before = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        if guard.checkers.contains_key(&entry.id) {
            return Gate::Waits;
        }
        match guard.checked.get(&entry.id) {
            Some(c)
                if c.files.as_ref() == files
                    && files.is_some()
                    && !matches!(c.found, Found::Refused(_)) =>
            {
                return match c.found {
                    Found::Nothing => Gate::Passed,
                    _ => Gate::Held,
                };
            }
            // Judged other files, or could not run: it looks again.
            Some(_) => guard.checked.remove(&entry.id).and_then(|c| match c.found {
                Found::Refused(why) => Some(why),
                _ => None,
            }),
            None => None,
        }
    };
    start(core, entry, files.cloned(), before).await
}

/// Starts the check of `entry` as it is now, when its agent asks for review.
pub(super) async fn begin(core: &Core, entry: &review::Entry) {
    if let Ok((_, files, _)) = review::listed(core, entry, None).await {
        gate(core, entry, files.as_ref()).await;
    }
}

/// Starts a check; `before` is why the last one could not run, so the lead
/// does not hear the same reason twice.
async fn start(
    core: &Core,
    entry: &review::Entry,
    files: Option<String>,
    before: Option<String>,
) -> Gate {
    if entry.mode != SessionMode::Isolated || entry.state != ReviewState::Open {
        return Gate::NotSet;
    }
    // The project's Pace (`docs/specs/coordinator-setup.md` §4): Lite and
    // Economy skip the step, Max and Ultra run Ovra's own check when the
    // project sets none.
    let pace = super::pace::of(core, &entry.project);
    let part = match crate::team::parts::for_check(core, &entry.project).await {
        _ if super::pace::skips_check(pace) => return Gate::NotSet,
        Ok(None) => match super::pace::checker(pace) {
            Some(part) => part,
            None => return Gate::NotSet,
        },
        Ok(Some(part)) => part,
        Err(why) => return refused(core, entry, why, files, before),
    };
    // A part still at work may change what the checker reads: its turn's
    // end looks again ([`on_status`]).
    if review::busy(core, &entry.session) {
        return Gate::Waits;
    }
    let (task, name, claim) = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let Some(task) = guard
            .tasks
            .iter()
            .find(|t| t.workers.iter().any(|w| w.session == entry.session))
        else {
            return Gate::NotSet;
        };
        let name = task
            .workers
            .iter()
            .find(|w| w.session == entry.session)
            .map(|w| w.name.clone())
            .unwrap_or_default();
        let task = task.id.clone();
        // One check per item: claimed before anything is awaited.
        if guard.checkers.contains_key(&entry.id) || guard.checked.contains_key(&entry.id) {
            return Gate::Waits;
        }
        guard.checker_claims += 1;
        let claim = guard.checker_claims;
        guard.checkers.insert(
            entry.id.clone(),
            Running {
                claim,
                session: None,
                part: entry.session.clone(),
                project: entry.project.clone(),
                template: part.template.clone(),
                files: files.clone(),
                finishing: false,
            },
        );
        (task, name, claim)
    };
    shown(core, &entry.project, &entry.id);
    // Whether it removed this start's own claim.
    let unclaim = || {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let mine = guard
            .checkers
            .get(&entry.id)
            .is_some_and(|r| r.claim == claim);
        if mine {
            guard.checkers.remove(&entry.id);
            drop(guard);
            shown(core, &entry.project, &entry.id);
        }
        mine
    };
    let room = super::slots::capacity(core, &entry.project);
    if room.research_limit == 0 {
        if !unclaim() {
            return Gate::Waits;
        }
        let why = "research agents are turned off in Settings".to_owned();
        return refused(core, entry, why, files, before);
    }
    if room.research_working >= room.research_limit {
        // It starts when a research place frees ([`start_waiting`]).
        unclaim();
        return Gate::Waits;
    }
    let started = launch(core, entry, &part, &name).await;
    let state = core.orchestration_state();
    match started {
        Ok(session) => {
            let mut guard = state.lock();
            match guard.checkers.get_mut(&entry.id) {
                Some(run) if run.claim == claim => {
                    run.session = Some(session.clone());
                    drop(guard);
                    if let Some(why) = part.fell_back {
                        board::record(core, &task, why);
                    }
                    // It may have ended before it was recorded.
                    let status = core.sessions().find(&session, |s| s.status().clone());
                    if let Ok(status) = status
                        && (status == AgentStatus::Idle || status.is_ended())
                    {
                        on_status(core, &session, &status);
                    }
                }
                // The part worked again meanwhile: this check is stale.
                _ => {
                    drop(guard);
                    let _ = crate::agents::stop(&core.agents_ctx(), session);
                }
            }
            Gate::Waits
        }
        // Another start took the last research place: it waits.
        Err(e) if e.code == ErrorCode::Conflict => {
            unclaim();
            Gate::Waits
        }
        Err(e) => {
            // The part worked again meanwhile: nothing to record.
            if !unclaim() {
                return Gate::Waits;
            }
            refused(core, entry, e.message, files, before)
        }
    }
}

async fn launch(
    core: &Core,
    entry: &review::Entry,
    part: &crate::team::parts::Part,
    name: &str,
) -> Result<SessionId, ProtocolError> {
    let (dir, worker) = super::review_folder(core, &entry.project, &entry.id)?;
    let item = review::item(core, entry).await?;
    let files: Vec<&str> = item
        .files
        .iter()
        .take(MAX_FILES)
        .map(|f| f.path.as_str())
        .collect();
    let new = NewSession {
        project: entry.project.clone(),
        agent: part.agent,
        mode: SessionMode::Research,
        prompt: prompt(
            entry.summary.as_deref(),
            &files,
            crate::team::parts::done_lines(core, &entry.project).as_deref(),
        ),
        context: (!part.note.is_empty()).then(|| crate::context::Context {
            text: part.note.clone(),
            images: Vec::new(),
        }),
        cwd: Some(dir),
        tools: None,
        from: MessageFrom::Ovra,
        account: None,
        queued: false,
        preparing: false,
        no_web: true,
        level: part.level.unwrap_or_default(),
        pick: None,
        plan_first: false,
        schedule: None,
        review_of_worker: worker,
        access: None,
        title: Some(format!("Check of {name}")),
        about: None,
    };
    crate::agents::start(&core.agents_ctx(), new)
        .await
        .map(|info| info.id)
}

/// Not checked is not passed: the person decides, and the lead hears why,
/// once per reason.
fn refused(
    core: &Core,
    entry: &review::Entry,
    why: String,
    files: Option<String>,
    before: Option<String>,
) -> Gate {
    core.orchestration_state().lock().checked.insert(
        entry.id.clone(),
        Checked {
            found: Found::Refused(why.clone()),
            files,
        },
    );
    if before.as_ref() == Some(&why) {
        return Gate::Held;
    }
    let name = crate::provenance::escaped(&worker_name(core, &entry.session).unwrap_or_default());
    let why = crate::provenance::escaped(&why);
    tell_lead(
        core,
        &entry.session,
        &format!("The check before Keep of worker {name} could not run: {why}"),
    );
    Gate::Held
}

/// Looks again at the items that wait, in the background: a research
/// place may have freed, or a part ended its turn. `only`: that part's.
pub(super) fn start_waiting(core: &Core, only: Option<&SessionId>) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let Ok(settings) = core.project_store().agent_settings() else {
        return;
    };
    let waiting: Vec<SessionId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|r| {
                only.is_none_or(|s| s == &r.session)
                    && r.requested
                    && r.state == ReviewState::Open
                    && r.mode == SessionMode::Isolated
                    && settings
                        .team
                        .get(&r.project)
                        .is_some_and(|steps| steps.checks.is_some())
                    && !guard.checkers.contains_key(&r.id)
                    && guard
                        .checked
                        .get(&r.id)
                        .is_none_or(|c| matches!(c.found, Found::Refused(_)))
            })
            .map(|r| r.session.clone())
            .collect()
    };
    if waiting.is_empty() {
        return;
    }
    let core = core.clone();
    runtime.spawn(async move {
        for session in waiting {
            if review::busy(&core, &session) {
                continue;
            }
            if let Some(entry) = review::of_session(&core, &session) {
                begin(&core, &entry).await;
            }
        }
    });
}

/// Whether `entry` may be kept as its `files` are now: the project sets no
/// check before Keep, or one found nothing in these very files. Starts
/// nothing.
pub(super) fn passed(core: &Core, entry: &review::Entry, files: Option<&String>) -> bool {
    let set = core
        .project_store()
        .agent_settings()
        .map(|s| {
            s.team
                .get(&entry.project)
                .is_some_and(|t| t.checks.is_some())
        })
        .unwrap_or(true);
    if !set {
        return true;
    }
    let state = core.orchestration_state();
    let guard = state.lock();
    !guard.checkers.contains_key(&entry.id)
        && files.is_some()
        && guard
            .checked
            .get(&entry.id)
            .is_some_and(|c| c.found == Found::Nothing && c.files.as_ref() == files)
}

/// Whether a check of `review` runs: Keep waits for it.
pub(super) fn running(state: &super::State, review: &ReviewId) -> bool {
    state.checkers.contains_key(review)
}

/// Follows `session`: a checker that ended its turn reports; a part that
/// works again is judged anew, once its turn ended.
pub(super) fn on_status(core: &Core, session: &SessionId, status: &AgentStatus) {
    if *status == AgentStatus::Working {
        forget(core, session);
        return;
    }
    if !(*status == AgentStatus::Idle || status.is_ended()) {
        return;
    }
    let done = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        // It stays claimed until [`finish`] recorded its answer.
        guard
            .checkers
            .iter_mut()
            .find(|(_, r)| r.session.as_ref() == Some(session) && !r.finishing)
            .map(|(id, r)| {
                r.finishing = true;
                (id.clone(), r.clone())
            })
    };
    let research = core
        .sessions()
        .find(session, |s| s.info().mode == SessionMode::Research)
        .unwrap_or(false);
    if let Some((id, run)) = done {
        finish(core, session, status, id, run);
    }
    if research {
        start_waiting(core, None);
    } else if *status == AgentStatus::Idle {
        start_waiting(core, Some(session));
    }
}

/// Records what the checker said, for the files it read: when they
/// changed while it read them, the next look checks again.
fn finish(core: &Core, session: &SessionId, status: &AgentStatus, id: ReviewId, run: Running) {
    let words = results::turn_words(core, session).unwrap_or_default();
    let answered = *status == AgentStatus::Idle;
    if !status.is_ended() {
        let _ = crate::agents::stop(&core.agents_ctx(), session.clone());
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        // Nothing can record it: the claim goes, so Keep does not wait.
        let state = core.orchestration_state();
        let mut guard = state.lock();
        if guard
            .checkers
            .get(&id)
            .is_some_and(|r| r.claim == run.claim)
        {
            guard.checkers.remove(&id);
            drop(guard);
            shown(core, &run.project, &id);
        }
        return;
    };
    let core = core.clone();
    runtime.spawn(async move {
        // Its claim goes in the same lock as its answer is recorded, so no
        // other check of these files starts in between.
        let release = |record: Option<Checked>| {
            let state = core.orchestration_state();
            let mut guard = state.lock();
            if guard
                .checkers
                .get(&id)
                .is_some_and(|r| r.claim == run.claim)
            {
                guard.checkers.remove(&id);
                if let Some(record) = record {
                    // A problem found in these files stands.
                    let stands = guard
                        .checked
                        .get(&id)
                        .is_some_and(|c| c.files == record.files && c.found == Found::Problems);
                    if !stands {
                        guard.checked.insert(id.clone(), record);
                    }
                }
                drop(guard);
                shown(&core, &run.project, &id);
            }
        };
        let open = review::find(&core, &id)
            .ok()
            .filter(|e| e.state == ReviewState::Open);
        // Decided meanwhile: nothing is left to tell.
        let Some(entry) = open else {
            release(None);
            return;
        };
        let now = review::listed(&core, &entry, None).await.ok().map(|l| l.1);
        if now.as_ref() != Some(&run.files) {
            release(None);
            start_waiting(&core, Some(&run.part));
            auto_keep::consider(&core, &run.part);
            return;
        }
        let clean = answered && says_nothing(&words);
        let found = if clean {
            Found::Nothing
        } else {
            Found::Problems
        };
        release(Some(Checked {
            found,
            files: run.files.clone(),
        }));
        if !clean {
            let name =
                crate::provenance::escaped(&worker_name(&core, &run.part).unwrap_or_default());
            let template = crate::provenance::escaped(&run.template);
            let answer: String = words.chars().take(MAX_ANSWER).collect();
            let what = if answer.trim().is_empty() {
                "ended without an answer".to_owned()
            } else {
                format!(
                    "found problems; check them before the part's work is kept:\n{}",
                    crate::untrusted::untrusted("check before keep", &answer)
                )
            };
            tell_lead(
                &core,
                &run.part,
                &format!("The check before Keep of worker {name} by {template} {what}"),
            );
        }
        auto_keep::consider(&core, &run.part);
    });
}

/// Drops what is known of `part`'s checks: it changes its files again.
fn forget(core: &Core, part: &SessionId) {
    let (stale, gone): (Vec<SessionId>, Vec<(ProjectId, ReviewId)>) = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let items: Vec<ReviewId> = guard
            .reviews
            .iter()
            .filter(|r| &r.session == part)
            .map(|r| r.id.clone())
            .collect();
        let mut stale = Vec::new();
        let mut gone = Vec::new();
        for id in items {
            guard.checked.remove(&id);
            if let Some(run) = guard.checkers.remove(&id) {
                stale.extend(run.session);
                gone.push((run.project, id));
            }
        }
        (stale, gone)
    };
    for session in stale {
        let _ = crate::agents::stop(&core.agents_ctx(), session);
    }
    for (project, id) in gone {
        shown(core, &project, &id);
    }
}

/// Tells clients that whether `id` is being checked changed.
fn shown(core: &Core, project: &ProjectId, id: &ReviewId) {
    core.emit(ReviewEvent::Changed {
        project: project.clone(),
        id: id.clone(),
    });
}

/// Its last paragraph says it found nothing, and it lists no problem
/// (an agent often says what it will read first).
fn says_nothing(words: &str) -> bool {
    let last = words.trim().rsplit("\n\n").next().unwrap_or("");
    let lists = words.lines().any(|line| {
        let line = line
            .trim_start()
            .trim_start_matches(['-', '*'])
            .trim_start();
        ["[high]", "[medium]", "[low]"]
            .iter()
            .any(|tag| line.to_ascii_lowercase().starts_with(tag))
    });
    !lists && last.trim().trim_end_matches('.').eq_ignore_ascii_case(NONE)
}

fn worker_name(core: &Core, part: &SessionId) -> Option<String> {
    let state = core.orchestration_state();
    let guard = state.lock();
    guard
        .tasks
        .iter()
        .flat_map(|t| t.workers.iter())
        .find(|w| &w.session == part)
        .map(|w| w.name.clone())
}

/// Tells `part`'s lead; a task without one shows it on its board, where
/// the person reads the task.
fn tell_lead(core: &Core, part: &SessionId, text: &str) {
    let task = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .tasks
            .iter()
            .find(|t| t.workers.iter().any(|w| &w.session == part))
            .map(|t| (t.solo, t.id.clone(), t.coordinator.clone()))
    };
    let Some((solo, task, lead)) = task else {
        return;
    };
    if solo {
        board::record(core, &task, text.to_owned());
        return;
    }
    // A lead that is stopping or gone simply misses the note.
    let _ = crate::agents::send(
        &core.agents_ctx(),
        lead,
        vec![(format!("Ovra: {text}"), MessageFrom::Ovra)],
    );
}

/// What the checker is asked: problems only, in the second opinion's
/// shape, or that there are none.
fn prompt(summary: Option<&str>, files: &[&str], done: Option<&str>) -> String {
    let summary = summary
        .map(|s| {
            format!(
                "\n\nThe agent's own summary:\n{}",
                crate::untrusted::untrusted("agent summary", s)
            )
        })
        .unwrap_or_default();
    // The person's own lines: a line the changes do not meet is a problem.
    let done = done
        .map(|d| {
            format!(
                "\n\nThe person's lines of what done means for every task; a line these \
                 changes do not meet is a problem:\n{d}"
            )
        })
        .unwrap_or_default();
    format!(
        "Check these changes before they are kept\n\nAnother agent made changes in the folder you \
         are in, as part of a task. Find real problems: a bug, a broken edge case, a test that \
         checks nothing, a bug hidden instead of fixed (what shows it turned off), something \
         missing, a security hole. Leave out style and taste. Only read \
         files: do not edit files or run commands.\n\nList at most 12 problems, most serious \
         first, one per line, exactly like this:\n- [high] path/to/file.ts:42 - what is wrong \
         and why it matters\nUse high, medium or low. If you find no real problem, answer only: \
         {NONE}.\n\nChanged files:\n{}{summary}{done}",
        crate::untrusted::untrusted("changed files", &files.join("\n"))
    )
}
