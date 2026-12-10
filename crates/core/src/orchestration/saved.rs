//! Tasks and review items across restarts, in the [`SessionStore`] as JSON
//! parts: the tasks, the review items, each task's board, each project's
//! Coordinator conversation, the copies made ahead and the check times. A
//! save writes only the parts that changed. Sessions are kept by the store
//! already; this keeps which task each belongs to and what its review
//! compares.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{State, board, check, coordinator, ready, review, tasks};
use crate::Core;
use crate::agents::Launch;
use crate::protocol::agents::SessionId;
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;
use crate::services::{SessionStore, ToolRole};

/// The part an older Ovra's single document became: read first, and
/// dropped at the next save.
const ALL: &str = "all";
/// Parts that are fields of the document: their own fields join it.
const FLAT: [&str; 2] = ["tasks", "reviews"];
/// Parts that are maps of the document, one part per entry, as
/// `<field>/<key>`.
const MAPS: [&str; 3] = ["boards", "coordinator", "numbers"];

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    tasks: Vec<tasks::Entry>,
    tasks_made: u64,
    reviews: Vec<review::Entry>,
    reviews_made: u64,
    boards: BTreeMap<TaskId, board::Board>,
    coordinator: BTreeMap<ProjectId, coordinator::Log>,
    ready: BTreeMap<ProjectId, ready::Ready>,
    check_times: BTreeMap<ProjectId, check::Times>,
    numbers: BTreeMap<TaskId, crate::protocol::stats::TaskNumbers>,
}

/// What each part in the store holds, by a hash of its JSON: a save
/// writes the parts whose hash changed and drops those no longer made.
#[derive(Debug, Default)]
pub(super) struct Written(BTreeMap<String, u64>);

/// What was saved, and what the store holds of it; nothing if it is
/// missing or cannot be read.
pub(super) fn load(store: &dyn SessionStore) -> (State, Written) {
    let parts = store.load_orchestration().unwrap_or_default();
    let written = Written(parts.iter().map(|(k, v)| (k.clone(), hash(v))).collect());
    let saved: Saved = joined(parts)
        .and_then(|doc| serde_json::from_value(doc).ok())
        .unwrap_or_default();
    let mut coordinator = saved.coordinator;
    for log in coordinator.values_mut() {
        log.close_unanswered(crate::agents::now_ms());
    }
    let state = State {
        tasks: saved.tasks,
        tasks_made: saved.tasks_made,
        reviews: saved.reviews,
        reviews_made: saved.reviews_made,
        boards: saved.boards,
        coordinator,
        ready: saved.ready,
        check_times: saved.check_times,
        numbers: saved.numbers,
        ..State::default()
    };
    (state, written)
}

/// The parts as one document: [`ALL`] first, then each part in its place.
/// `None` when a part cannot be read.
fn joined(parts: Vec<(String, String)>) -> Option<Value> {
    let mut doc = Map::new();
    let (all, parts): (Vec<_>, Vec<_>) = parts.into_iter().partition(|(k, _)| k == ALL);
    for (_, json) in all {
        let Value::Object(fields) = serde_json::from_str(&json).ok()? else {
            return None;
        };
        doc = fields;
    }
    for (key, json) in parts {
        let value: Value = serde_json::from_str(&json).ok()?;
        if FLAT.contains(&key.as_str()) {
            let Value::Object(fields) = value else {
                return None;
            };
            doc.extend(fields);
        } else if let Some((field, entry)) = key.split_once('/') {
            let map = doc
                .entry(field)
                .or_insert_with(|| Value::Object(Map::new()));
            map.as_object_mut()?.insert(entry.to_owned(), value);
        } else {
            doc.insert(key, value);
        }
    }
    Some(Value::Object(doc))
}

/// Writes the parts of `state` that differ from what `written` says the
/// store holds, and drops the parts no longer made.
pub(super) fn save(store: &dyn SessionStore, state: &State, written: &mut Written) {
    let Some(parts) = parts(state) else {
        return;
    };
    let changed: Vec<(String, String)> = parts
        .iter()
        .filter(|(key, json)| written.0.get(*key) != Some(&hash(json)))
        .map(|(key, json)| (key.clone(), json.clone()))
        .collect();
    let gone: Vec<String> = written
        .0
        .keys()
        .filter(|key| !parts.contains_key(*key))
        .cloned()
        .collect();
    if changed.is_empty() && gone.is_empty() {
        return;
    }
    if store.save_orchestration(&changed, &gone).is_ok() {
        written.0 = parts.iter().map(|(k, v)| (k.clone(), hash(v))).collect();
    }
}

/// `state` as JSON parts by key; `None` if it cannot be written.
fn parts(state: &State) -> Option<BTreeMap<String, String>> {
    #[derive(Serialize)]
    struct Tasks<'a> {
        tasks: &'a [tasks::Entry],
        tasks_made: u64,
    }
    #[derive(Serialize)]
    struct Reviews<'a> {
        reviews: &'a [review::Entry],
        reviews_made: u64,
    }
    let mut parts = BTreeMap::new();
    let tasks = Tasks {
        tasks: &state.tasks,
        tasks_made: state.tasks_made,
    };
    parts.insert("tasks".to_owned(), json(&tasks)?);
    let reviews = Reviews {
        reviews: &state.reviews,
        reviews_made: state.reviews_made,
    };
    parts.insert("reviews".to_owned(), json(&reviews)?);
    parts.insert("ready".to_owned(), json(&state.ready)?);
    parts.insert("check_times".to_owned(), json(&state.check_times)?);
    for (task, board) in &state.boards {
        parts.insert(format!("{}/{}", MAPS[0], task.0), json(board)?);
    }
    for (project, log) in &state.coordinator {
        parts.insert(format!("{}/{}", MAPS[1], project.0), json(log)?);
    }
    for (task, numbers) in &state.numbers {
        parts.insert(format!("{}/{}", MAPS[2], task.0), json(numbers)?);
    }
    Some(parts)
}

fn json<T: Serialize + ?Sized>(value: &T) -> Option<String> {
    serde_json::to_string(value).ok()
}

fn hash(json: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    json.hash(&mut hasher);
    hasher.finish()
}

/// Matches the loaded state with the kept sessions: drops what belongs to
/// sessions that are gone (with their project, or forgotten as old), and
/// gives the task's sessions their role and folder back, so that resuming
/// a worker continues in its worktree and a coordinator keeps its tools.
pub(crate) fn restore(core: &Core) {
    let kept = |id: &SessionId| core.sessions().find(id, |_| ()).is_ok();
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    state.reviews.retain(|r| kept(&r.session));
    state.tasks.retain(|t| kept(&t.coordinator));
    let tasks: Vec<_> = state.tasks.iter().map(|t| t.id.clone()).collect();
    state.boards.retain(|task, _| tasks.contains(task));
    coordinator::retain(core, &mut state.coordinator);
    for task in &mut state.tasks {
        task.workers.retain(|w| kept(&w.session));
    }
    for task in &state.tasks {
        // A solo task's coordinator is its one worker, relaunched below.
        if !task.solo
            && let Ok(project) = core.project_store().get(&task.project)
        {
            relaunch(
                core,
                &task.coordinator,
                project.root.into(),
                ToolRole::Coordinator,
            );
        }
        for worker in &task.workers {
            relaunch(
                core,
                &worker.session,
                worker.worktree.clone().into(),
                ToolRole::Worker,
            );
        }
    }
    super::ready::restore(core, &mut state);
    orchestration.save(&state);
    let leads: Vec<SessionId> = state.tasks.iter().map(|t| t.coordinator.clone()).collect();
    drop(state);
    // A question answered in words while an older Ovra ran waits no more.
    for lead in &leads {
        super::board::settle_quoted(core, lead);
    }
}

fn relaunch(core: &Core, session: &SessionId, cwd: PathBuf, role: ToolRole) {
    let _ = core.sessions().find(session, |s| {
        if s.launch().is_none() {
            s.set_launch(Launch {
                cwd,
                tools: Some(role),
            });
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fakes::MemorySessions;

    fn part(key: &str, json: &str) -> (String, String) {
        (key.to_owned(), json.to_owned())
    }

    fn keys(store: &MemorySessions) -> Vec<String> {
        let parts = store.load_orchestration().expect("load");
        parts.into_iter().map(|(k, _)| k).collect()
    }

    #[test]
    fn the_single_document_of_before_is_read_and_split_at_the_next_save() {
        let store = MemorySessions::default();
        let board = serde_json::to_string(&board::Board::default()).expect("board");
        let all = format!(r#"{{"tasks_made":7,"reviews_made":2,"boards":{{"t1":{board}}}}}"#);
        store
            .save_orchestration(&[part(ALL, &all)], &[])
            .expect("seed");

        let (state, mut written) = load(&store);
        assert_eq!((state.tasks_made, state.reviews_made), (7, 2));
        assert!(state.boards.contains_key(&TaskId("t1".into())));
        save(&store, &state, &mut written);
        assert_eq!(
            keys(&store),
            ["boards/t1", "check_times", "ready", "reviews", "tasks"]
        );

        let (again, _) = load(&store);
        assert_eq!((again.tasks_made, again.reviews_made), (7, 2));
        assert!(again.boards.contains_key(&TaskId("t1".into())));
    }

    #[test]
    fn a_save_writes_only_what_changed() {
        let store = MemorySessions::default();
        let (mut state, mut written) = load(&store);
        state.tasks_made = 1;
        save(&store, &state, &mut written);
        // Spoil two parts behind Ovra's back: a save that changes neither
        // leaves them, one that changes the tasks writes those again.
        let spoilt = [part("tasks", "{}"), part("ready", "[]")];
        store.save_orchestration(&spoilt, &[]).expect("spoil");
        save(&store, &state, &mut written);
        state.tasks_made = 2;
        save(&store, &state, &mut written);
        let parts: BTreeMap<_, _> = store
            .load_orchestration()
            .expect("load")
            .into_iter()
            .collect();
        assert_eq!(parts["tasks"], r#"{"tasks":[],"tasks_made":2}"#);
        assert_eq!(parts["ready"], "[]");

        // A board that goes is dropped from the store.
        state
            .boards
            .insert(TaskId("t9".into()), board::Board::default());
        save(&store, &state, &mut written);
        assert!(keys(&store).contains(&"boards/t9".to_owned()));
        state.boards.clear();
        save(&store, &state, &mut written);
        assert!(!keys(&store).contains(&"boards/t9".to_owned()));
    }
}
