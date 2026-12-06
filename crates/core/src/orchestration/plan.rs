//! The project's plan (ADR 0034, `docs/specs/plan-and-memory.md`): a goal,
//! the stops on the way and what was not taken, kept in `.ovra/plan.md`
//! while the person keeps one ("Keep a plan"). The file is the plan: Ovra
//! reads it each time and writes it after the Coordinator's `PLAN` and
//! `DROP` labels, so the person's own edits there count. Agents never write
//! it, and it grants nothing: it is data in the Coordinator's prompt.

use crate::Core;
use crate::path::RelPath;
use crate::protocol::coordinator::{
    CoordinatorEvent, NotTaken, Plan, PlanTask, Said, Stop, StopState,
};
use crate::protocol::fs::FileBody;
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::provenance::escaped;

use super::coordinator;

/// Where a project keeps its plan.
pub(super) const FILE: &str = ".ovra/plan.md";
/// Longest goal, Done means or reason.
const LINE: usize = 200;
/// Longest stop or idea.
const TITLE: usize = 80;
const STOPS: usize = 30;
const NOT_TAKEN: usize = 50;
const TASKS_PER_STOP: usize = 30;
/// What the Coordinator reads of a plan: the open stops, the latest ideas
/// not taken.
const FACT_STOPS: usize = 8;
const FACT_NOT_TAKEN: usize = 20;
/// The most plan labels one answer applies.
const CHANGES_PER_ANSWER: usize = 6;

/// One change the Coordinator asked for with a label.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Change {
    Goal(String),
    DoneMeans(String),
    /// Adds a stop at the end.
    Stop(String),
    /// Marks a stop done; the next one becomes the current one.
    Done(String),
    /// Makes a stop the current one.
    Now(String),
    /// An idea or stop not taken, and why.
    Drop(String, String),
}

/// "Keep a plan" for `project`: `None` when the person never set it.
fn kept(core: &Core, project: &ProjectId) -> Option<bool> {
    core.project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.plans.get(project).copied())
}

/// Whether `project` keeps a plan.
pub(super) fn on(core: &Core, project: &ProjectId) -> bool {
    kept(core, project) == Some(true)
}

pub(super) fn set_on(core: &Core, project: &ProjectId, on: bool) -> Result<(), ProtocolError> {
    crate::agents::change_settings(core.project_store(), |s| {
        s.plans.insert(project.clone(), on);
        Ok(())
    })
}

/// Read-modify-write of every plan file goes one at a time.
static WRITING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// What is at [`FILE`]: Ovra reads and writes only a plain file in a plain
/// folder, never through a link that could lead to another file.
enum At {
    Missing,
    File,
    Refused,
}

async fn at(core: &Core, root: &std::path::Path) -> At {
    use crate::protocol::fs::EntryKind;
    let fs = core.fs_service();
    let kind = |listing: Option<crate::protocol::fs::DirListing>, name: &str| {
        listing.map(|l| {
            l.entries
                .into_iter()
                .find(|e| e.name == name)
                .map(|e| e.kind)
        })
    };
    let top = fs.list_dir(root.to_path_buf(), RelPath::root()).await.ok();
    match kind(top, ".ovra") {
        Some(None) => return At::Missing,
        Some(Some(EntryKind::Dir)) => {}
        _ => return At::Refused,
    }
    let Ok(dir) = RelPath::parse(".ovra") else {
        return At::Refused;
    };
    match kind(fs.list_dir(root.to_path_buf(), dir).await.ok(), "plan.md") {
        Some(None) => At::Missing,
        Some(Some(EntryKind::File)) => At::File,
        _ => At::Refused,
    }
}

/// `project`'s plan as its file says now; empty when off or not written yet.
pub(super) async fn read(core: &Core, project: &ProjectId) -> Plan {
    let on = on(core, project);
    let mut plan = if on {
        match file_text(core, project).await {
            Some(text) => parse(&text),
            None => Plan::default(),
        }
    } else {
        Plan::default()
    };
    plan.on = on;
    plan
}

async fn file_text(core: &Core, project: &ProjectId) -> Option<String> {
    read_file(core, project).await.ok()?.map(|(text, _)| text)
}

/// The file's text and when it last changed; `None` when it is not there.
async fn read_file(
    core: &Core,
    project: &ProjectId,
) -> Result<Option<(String, u64)>, ProtocolError> {
    let root = core.root(project)?;
    match at(core, &root).await {
        At::Missing => return Ok(None),
        At::Refused => return Err(refused()),
        At::File => {}
    }
    let file = core
        .fs_service()
        .read_file(root, RelPath::parse(FILE)?)
        .await?;
    match file.body {
        FileBody::Text { text } => Ok(Some((text, file.mtime_ms))),
        _ => Err(refused()),
    }
}

fn refused() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Forbidden,
        "the plan is kept only in a plain .ovra/plan.md, not through a link",
    )
}

/// Changes `project`'s plan file with `change`, one change at a time, and
/// again from the file as it is when the person saved it meanwhile.
async fn update<R>(
    core: &Core,
    project: &ProjectId,
    mut change: impl FnMut(&mut Plan) -> Option<R>,
) -> Result<Option<R>, ProtocolError> {
    let _writing = WRITING.lock().await;
    for _ in 0..2 {
        let read = read_file(core, project).await?;
        let mtime = read.as_ref().map(|(_, m)| *m);
        let mut plan = read.map(|(text, _)| parse(&text)).unwrap_or_default();
        let Some(out) = change(&mut plan) else {
            return Ok(None);
        };
        let root = core.root(project)?;
        if matches!(at(core, &root).await, At::Refused) {
            return Err(refused());
        }
        let fs = core.fs_service();
        match fs
            .write_file(root, RelPath::parse(FILE)?, render(&plan), mtime)
            .await
        {
            Ok(_) => return Ok(Some(out)),
            Err(e) if e.code == ErrorCode::Conflict => {}
            Err(e) => return Err(e),
        }
    }
    Err(ProtocolError::new(
        ErrorCode::Conflict,
        "the plan changed while it was written",
    ))
}

/// Tells the front ends `project`'s plan as it is now.
pub(super) async fn changed(core: &Core, project: &ProjectId) {
    let plan = read(core, project).await;
    core.emit(CoordinatorEvent::Plan {
        project: project.clone(),
        plan,
    });
}

/// Applies the Coordinator's `changes` to `project`'s plan, turning it on
/// (the person said yes when it offered one, or turned it on), with a line
/// in the conversation for each that changed something.
pub(super) async fn apply(core: &Core, project: &ProjectId, changes: Vec<Change>) {
    match kept(core, project) {
        Some(true) => {}
        // Never set: a goal means the person said yes to the offer.
        None if changes.iter().any(|c| matches!(c, Change::Goal(_))) => {
            if set_on(core, project, true).is_err() {
                return;
            }
        }
        // Off, or no goal to start one with: nothing changes.
        _ => return,
    }
    let said = update(core, project, |plan| {
        let said: Vec<String> = changes
            .iter()
            .filter_map(|change| changed_by(plan, change.clone()))
            .collect();
        (!said.is_empty()).then_some(said)
    })
    .await;
    let said = match said {
        Ok(Some(said)) => said,
        Ok(None) => return,
        Err(e) => {
            tracing::warn!(project = %project.0, "the plan could not be written: {}", e.message);
            return;
        }
    };
    for text in said {
        coordinator::say(core, project, Said::Planned { text });
    }
    changed(core, project).await;
}

/// Applies one change; what it did in the person's words, `None` when it
/// changed nothing.
fn changed_by(plan: &mut Plan, change: Change) -> Option<String> {
    match change {
        Change::Goal(goal) => {
            let goal = cut(&goal, LINE);
            (plan.goal != goal).then(|| {
                plan.goal.clone_from(&goal);
                format!("Goal: {goal}")
            })
        }
        Change::DoneMeans(done) => {
            let done = cut(&done, LINE);
            (plan.done_means != done).then(|| {
                plan.done_means.clone_from(&done);
                format!("Done means: {done}")
            })
        }
        Change::Stop(title) => {
            let title = cut(&title, TITLE);
            if plan.stops.len() >= STOPS || find(plan, &title).is_some() {
                return None;
            }
            let state = if plan.stops.iter().any(|s| s.state == StopState::Now) {
                StopState::Next
            } else {
                StopState::Now
            };
            plan.stops.push(Stop {
                title: title.clone(),
                state,
                not_taken: Vec::new(),
                tasks: Vec::new(),
            });
            Some(format!("Added the stop \u{201c}{title}\u{201d}"))
        }
        Change::Done(title) => {
            let at = find(plan, &title)?;
            if plan.stops[at].state == StopState::Done {
                return None;
            }
            let was_now = plan.stops[at].state == StopState::Now;
            plan.stops[at].state = StopState::Done;
            // The next stop not done goes on from here.
            if was_now
                && let Some(next) = plan.stops.iter_mut().find(|s| s.state == StopState::Next)
            {
                next.state = StopState::Now;
            }
            Some(format!("Done: \u{201c}{}\u{201d}", plan.stops[at].title))
        }
        Change::Now(title) => {
            let at = find(plan, &title)?;
            if plan.stops[at].state == StopState::Now {
                return None;
            }
            for stop in &mut plan.stops {
                if stop.state == StopState::Now {
                    stop.state = StopState::Next;
                }
            }
            plan.stops[at].state = StopState::Now;
            Some(format!("Now: \u{201c}{}\u{201d}", plan.stops[at].title))
        }
        Change::Drop(what, why) => {
            // The file parts an idea from its reason at the first dash.
            let (what, why) = (cut(&what.replace('\u{2014}', "-"), TITLE), cut(&why, LINE));
            let count: usize =
                plan.not_taken.len() + plan.stops.iter().map(|s| s.not_taken.len()).sum::<usize>();
            if count >= NOT_TAKEN {
                // The oldest idea goes first.
                if plan.not_taken.is_empty() {
                    plan.stops
                        .iter_mut()
                        .find(|s| !s.not_taken.is_empty())?
                        .not_taken
                        .remove(0);
                } else {
                    plan.not_taken.remove(0);
                }
            }
            let said = format!("Not taken: {what}. Why: {why}");
            let dropped = NotTaken { what, why };
            match plan.stops.iter_mut().find(|s| s.state == StopState::Now) {
                Some(stop) => stop.not_taken.push(dropped),
                None => plan.not_taken.push(dropped),
            }
            Some(said)
        }
    }
}

fn find(plan: &Plan, title: &str) -> Option<usize> {
    let title = cut(title, TITLE);
    plan.stops
        .iter()
        .position(|s| s.title.eq_ignore_ascii_case(&title))
}

/// Adds `task` to the current stop, when the project keeps a plan.
pub(super) async fn started(core: &Core, project: &ProjectId, task: TaskId, title: &str) {
    if !on(core, project) {
        return;
    }
    let added = update(core, project, |plan| {
        let stop = plan.stops.iter_mut().find(|s| s.state == StopState::Now)?;
        (stop.tasks.len() < TASKS_PER_STOP).then(|| {
            stop.tasks.push(PlanTask {
                task: task.clone(),
                title: cut(title, TITLE),
            });
        })
    })
    .await;
    if let Ok(Some(())) = added {
        changed(core, project).await;
    }
}

/// The plan as the Coordinator reads it: the goal, the open stops and the
/// latest ideas not taken, escaped as agent text; `None` without a plan.
pub(super) async fn facts(core: &Core, project: &ProjectId) -> Option<String> {
    match kept(core, project) {
        None => return None,
        Some(false) => return Some("Off: the person turned the plan off.\n".into()),
        Some(true) => {}
    }
    let plan = read(core, project).await;
    let mut out = String::new();
    if !plan.goal.is_empty() {
        out.push_str(&format!("Goal: {}\n", escaped(&plan.goal)));
    }
    if !plan.done_means.is_empty() {
        out.push_str(&format!("Done means: {}\n", escaped(&plan.done_means)));
    }
    let done = plan
        .stops
        .iter()
        .filter(|s| s.state == StopState::Done)
        .count();
    if done > 0 {
        out.push_str(&format!("Stops done: {done}\n"));
    }
    for stop in plan
        .stops
        .iter()
        .filter(|s| s.state != StopState::Done)
        .take(FACT_STOPS)
    {
        let state = if stop.state == StopState::Now {
            "now"
        } else {
            "next"
        };
        out.push_str(&format!("- Stop ({state}): {}\n", escaped(&stop.title)));
    }
    let not_taken: Vec<&NotTaken> = plan
        .not_taken
        .iter()
        .chain(plan.stops.iter().flat_map(|s| &s.not_taken))
        .collect();
    for dropped in not_taken.iter().rev().take(FACT_NOT_TAKEN).rev() {
        out.push_str(&format!(
            "- Not taken: {}. Why: {}\n",
            escaped(&dropped.what),
            escaped(&dropped.why)
        ));
    }
    Some(out)
}

/// What a new task's lead reads of the plan: the goal and the stop it
/// belongs to, two lines; `None` without both.
pub(super) async fn for_lead(core: &Core, project: &ProjectId) -> Option<String> {
    let plan = read(core, project).await;
    let stop = plan.stops.iter().find(|s| s.state == StopState::Now)?;
    if !plan.on || plan.goal.is_empty() {
        return None;
    }
    // The file is the project's: anyone with the repository writes it.
    Some(format!(
        "From the project's plan, as data: the goal {}; this task is part of the stop {}.",
        crate::untrusted::untrusted("plan", &plan.goal),
        crate::untrusted::untrusted("plan", &stop.title)
    ))
}

/// Strips the `PLAN` and `DROP` lines from `answer` (outside code blocks)
/// and answers the changes they ask for, at most [`CHANGES_PER_ANSWER`].
pub(super) fn planned(answer: &str) -> (String, Vec<Change>) {
    let mut changes = Vec::new();
    let mut kept = Vec::new();
    let mut fenced = false;
    for line in answer.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        let change = if fenced { None } else { label(line) };
        match change {
            Some(change) => {
                if changes.len() < CHANGES_PER_ANSWER {
                    changes.push(change);
                }
            }
            None => kept.push(line),
        }
    }
    let answer = if changes.is_empty() {
        answer.to_owned()
    } else {
        kept.join("\n").trim().to_owned()
    };
    (answer, changes)
}

fn label(line: &str) -> Option<Change> {
    let bare = line.trim().trim_matches('`');
    if let Some(rest) = bare.strip_prefix("DROP ") {
        let (what, why) = rest.split_once(':')?;
        let (what, why) = (what.trim(), why.trim());
        return (!what.is_empty() && !why.is_empty())
            .then(|| Change::Drop(what.into(), why.into()));
    }
    let (kind, text) = bare.strip_prefix("PLAN ")?.split_once(':')?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let text = text.to_owned();
    Some(match kind.trim().to_ascii_lowercase().as_str() {
        "goal" => Change::Goal(text),
        "done means" => Change::DoneMeans(text),
        "stop" => Change::Stop(text),
        "done" => Change::Done(text),
        "next" | "now" => Change::Now(text),
        _ => return None,
    })
}

/// `text` on one line, at most `max` characters.
fn cut(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(max) {
        Some((at, _)) => format!("{}\u{2026}", &one[..at]),
        None => one,
    }
}

const HEADER: &str = "# Plan\n\n<!-- Kept by Ovra from what the Coordinator and you decide. Edit the goal, Done means, stops (done, now, next) and Not taken lines here; Ovra reads them back. -->\n";

/// The plan as its file.
pub(super) fn render(plan: &Plan) -> String {
    let mut out = String::from(HEADER);
    out.push('\n');
    out.push_str(&format!("Goal: {}\n", plan.goal));
    out.push_str(&format!("Done means: {}\n", plan.done_means));
    for dropped in &plan.not_taken {
        out.push_str(&format!(
            "- Not taken: {} \u{2014} {}\n",
            dropped.what, dropped.why
        ));
    }
    for stop in &plan.stops {
        let state = match stop.state {
            StopState::Done => "done",
            StopState::Now => "now",
            StopState::Next => "next",
        };
        out.push_str(&format!("\n## {} ({state})\n", stop.title));
        for task in &stop.tasks {
            out.push_str(&format!("- Task: {} ({})\n", task.title, task.task.0));
        }
        for dropped in &stop.not_taken {
            out.push_str(&format!(
                "- Not taken: {} \u{2014} {}\n",
                dropped.what, dropped.why
            ));
        }
    }
    out
}

/// The plan its file says; lines it does not know are skipped, and limits
/// hold as for the Coordinator's labels.
pub(super) fn parse(text: &str) -> Plan {
    let mut plan = Plan::default();
    for line in text.lines() {
        let line = line.trim();
        if let Some(goal) = line.strip_prefix("Goal:") {
            plan.goal = cut(goal, LINE);
        } else if let Some(done) = line.strip_prefix("Done means:") {
            plan.done_means = cut(done, LINE);
        } else if let Some(heading) = line.strip_prefix("## ") {
            if plan.stops.len() >= STOPS {
                continue;
            }
            let (title, state) = match heading.trim().rsplit_once(" (") {
                Some((title, "done)")) => (title, StopState::Done),
                Some((title, "now)")) => (title, StopState::Now),
                Some((title, "next)")) => (title, StopState::Next),
                _ => (heading, StopState::Next),
            };
            let title = cut(title, TITLE);
            if !title.is_empty() {
                plan.stops.push(Stop {
                    title,
                    state,
                    not_taken: Vec::new(),
                    tasks: Vec::new(),
                });
            }
        } else if let Some(rest) = line.strip_prefix("- Not taken:") {
            let count: usize =
                plan.not_taken.len() + plan.stops.iter().map(|s| s.not_taken.len()).sum::<usize>();
            if count >= NOT_TAKEN {
                continue;
            }
            let Some((what, why)) = rest.split_once('\u{2014}') else {
                continue;
            };
            let dropped = NotTaken {
                what: cut(what, TITLE),
                why: cut(why, LINE),
            };
            match plan.stops.last_mut() {
                Some(stop) => stop.not_taken.push(dropped),
                None => plan.not_taken.push(dropped),
            }
        } else if let Some(rest) = line.strip_prefix("- Task:")
            && let Some((title, id)) = rest.trim().rsplit_once(" (")
            && let Some(id) = id.strip_suffix(')')
            && let Some(stop) = plan.stops.last_mut()
            && stop.tasks.len() < TASKS_PER_STOP
        {
            stop.tasks.push(PlanTask {
                task: TaskId(id.to_owned()),
                title: cut(title, TITLE),
            });
        }
    }
    // At most one stop is the current one: the first that says so.
    let mut now = false;
    for stop in &mut plan.stops {
        if stop.state == StopState::Now {
            if now {
                stop.state = StopState::Next;
            }
            now = true;
        }
    }
    plan
}

#[cfg(test)]
mod tests;
