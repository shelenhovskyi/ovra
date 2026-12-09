//! Later (`docs/specs/later.md`, ADR 0039): what a project keeps to do
//! later, kept with its Coordinator conversation. The person, the
//! Coordinator and task leads add items; only the person starts one.

use super::Result;
use crate::Core;
use crate::agents::now_ms;
use crate::protocol::audit::DecidedBy;
use crate::protocol::coordinator::{
    CoordinatorEvent, CoordinatorRequest, CoordinatorResponse, LaterFrom, LaterItem, Said,
};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};

/// The longest title, in characters.
const TITLE: usize = 120;
/// The longest note, in characters.
const NOTE: usize = 2_000;
/// How many items a project keeps.
const ITEMS: usize = 200;
/// How many dropped items Undo can still bring back.
const DROPPED: usize = 20;

/// `coordinator.later*`.
pub(super) fn handle(core: &Core, request: CoordinatorRequest, by: &DecidedBy) -> Result<Response> {
    let ok = Ok(Response::Ok(OkResponse::Ok));
    match request {
        CoordinatorRequest::Later { project } => {
            core.project_store().get(&project)?;
            Ok(Response::Coordinator(CoordinatorResponse::Later {
                items: items(core, &project),
            }))
        }
        CoordinatorRequest::LaterAdd {
            project,
            title,
            note,
        } => {
            core.project_store().get(&project)?;
            add(
                core,
                &project,
                &title,
                note.as_deref(),
                LaterFrom::You,
                None,
            )?;
            ok
        }
        CoordinatorRequest::LaterEdit {
            project,
            id,
            title,
            note,
        } => {
            core.project_store().get(&project)?;
            let title = title_of(&title)?;
            let note = note.as_deref().and_then(note_of);
            change(core, &project, |items, _| {
                let item = items.iter_mut().find(|i| i.id == id)?;
                item.title = title;
                item.note = note;
                Some(())
            })
            .ok_or_else(|| super::not_found("the item"))?;
            ok
        }
        CoordinatorRequest::LaterDrop { project, id } => {
            core.project_store().get(&project)?;
            change(core, &project, |items, dropped| {
                let at = items.iter().position(|i| i.id == id)?;
                dropped.push((at, items.remove(at)));
                if dropped.len() > DROPPED {
                    dropped.remove(0);
                }
                Some(())
            });
            ok
        }
        CoordinatorRequest::LaterUndrop { project, id } => {
            core.project_store().get(&project)?;
            change(core, &project, |items, dropped| {
                let at = dropped.iter().rposition(|(_, i)| i.id == id)?;
                let (place, item) = dropped.remove(at);
                if items.iter().any(|i| i.id == id) {
                    return None;
                }
                items.insert(place.min(items.len()), item);
                Some(())
            });
            ok
        }
        CoordinatorRequest::LaterMove {
            project,
            id,
            before,
        } => {
            core.project_store().get(&project)?;
            change(core, &project, |items, _| {
                let at = items.iter().position(|i| i.id == id)?;
                let item = items.remove(at);
                let to = before
                    .and_then(|b| items.iter().position(|i| i.id == b))
                    .unwrap_or(items.len());
                items.insert(to, item);
                (at != to).then_some(())
            });
            ok
        }
        CoordinatorRequest::LaterStart { project, id } => {
            core.project_store().get(&project)?;
            let access = super::coordinator::phone_access(core, &project, by);
            start(core, &project, id, access)?;
            ok
        }
        _ => Err(ProtocolError::new(
            ErrorCode::Internal,
            "not a Later request",
        )),
    }
}

/// What `project` keeps for later, in the person's order.
pub(super) fn items(core: &Core, project: &ProjectId) -> Vec<LaterItem> {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state
        .coordinator
        .get(project)
        .map(|log| log.later.clone())
        .unwrap_or_default()
}

/// Keeps `title` (and `note`) for later, last.
pub(super) fn add(
    core: &Core,
    project: &ProjectId,
    title: &str,
    note: Option<&str>,
    from: LaterFrom,
    line: Option<u64>,
) -> Result<LaterItem> {
    let title = title_of(title)?;
    let note = note.and_then(note_of);
    let mut made = None;
    let mut full = false;
    change(core, project, |items, _| {
        if items.len() >= ITEMS {
            full = true;
            return None;
        }
        let item = LaterItem {
            id: 0,
            title,
            note,
            from,
            at_ms: now_ms(),
            line,
        };
        items.push(item);
        made = items.last().cloned();
        Some(())
    });
    if full {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            format!("Later holds {ITEMS} items already: start or drop some first"),
        ));
    }
    made.ok_or_else(|| ProtocolError::new(ErrorCode::Internal, "the item was not kept"))
}

/// Takes out of Later what was kept from the person's line `line`: its
/// task started after all.
pub(super) fn started_line(core: &Core, project: &ProjectId, line: u64) {
    change(core, project, |items, _| {
        let before = items.len();
        items.retain(|i| i.line != Some(line));
        (items.len() != before).then_some(())
    });
}

/// Start on item `id`: its title becomes the person's line in the
/// Coordinator conversation and a task starts for it there, as the
/// Coordinator starts one; the item leaves Later. An agent's note reaches
/// the lead as data, never as the person's words (ADR 0039).
fn start(core: &Core, project: &ProjectId, id: u64, access: Option<AccessLevel>) -> Result<()> {
    crate::agents::not_read_only(&core.agents_ctx(), project)?;
    let mut taken = None;
    change(core, project, |items, _| {
        let at = items.iter().position(|i| i.id == id)?;
        taken = Some(items.remove(at));
        Some(())
    });
    let item = taken.ok_or_else(|| super::not_found("the item"))?;
    let (text, brief) = match (&item.from, item.note) {
        (LaterFrom::You, Some(note)) => (format!("{}\n\n{note}", item.title), None),
        (LaterFrom::You, None) => (item.title.clone(), None),
        (_, note) => (item.title.clone(), note),
    };
    let reply_to = super::coordinator::say(
        core,
        project,
        Said::You {
            text: text.clone(),
            context: Vec::new(),
            edited: false,
        },
    );
    let (core, project) = (core.downgrade(), project.clone());
    tokio::spawn(async move {
        let Some(core) = core.upgrade() else { return };
        let with = super::tasks::Split {
            agent: Default::default(),
            levels: Default::default(),
            access,
            account: None,
            brief,
            earlier: None,
            about: None,
        };
        let task = super::tasks::start_split(&core, project.clone(), text, &[], with).await;
        super::coordinator::started(&core, &project, reply_to, &task, None);
    });
    Ok(())
}

/// Changes `project`'s items with `change`, which gets them and the ones
/// dropped lately; when it says it changed them, gives new items their
/// ids, saves and tells the front ends.
fn change(
    core: &Core,
    project: &ProjectId,
    change: impl FnOnce(&mut Vec<LaterItem>, &mut Vec<(usize, LaterItem)>) -> Option<()>,
) -> Option<()> {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    change(&mut log.later, &mut log.later_dropped)?;
    for item in log.later.iter_mut().filter(|i| i.id == 0) {
        log.later_made += 1;
        item.id = log.later_made;
    }
    let items = log.later.clone();
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Later {
        project: project.clone(),
        items,
    });
    Some(())
}

/// A title on one line, at most [`TITLE`] characters.
fn title_of(text: &str) -> Result<String> {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.is_empty() {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the title is empty",
        ));
    }
    Ok(cut(&line, TITLE))
}

fn note_of(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| cut(text, NOTE))
}

fn cut(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{}…", text[..at].trim_end()),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_are_one_line_and_cut() {
        assert_eq!(
            title_of("  Tests\n for   the sheet ").expect("a title"),
            "Tests for the sheet"
        );
        assert!(title_of(" \n ").is_err());
        let long = "a".repeat(130);
        assert_eq!(title_of(&long).expect("a title").chars().count(), TITLE + 1);
        assert_eq!(note_of("  "), None);
        assert_eq!(note_of(" why \n").as_deref(), Some("why"));
    }
}
