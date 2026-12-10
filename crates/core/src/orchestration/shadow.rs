//! Stage 2 of ADR 0042: today's tasks written into the task graph as they
//! change, each task's changes kept in its journal (`task/<id>`), and the
//! graph's "working" compared with today's rule ([`super::state`]). A
//! difference goes into the journal `shadow/differences`, once while it
//! lasts. Nothing acts on the graph yet.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use super::graph::{self, Edge, EdgeKind, End, Event, Graph, Node, NodeState};
use super::{State, prepare, state::at_work_of};
use crate::Core;
use crate::protocol::agents::{AgentStatus, SessionId};
use crate::protocol::orchestration::{AfterStart, TaskId};
use crate::protocol::review::ReviewState;
use crate::services::SessionStore;

/// Where differences are written.
pub(super) const DIFFERENCES: &str = "shadow/differences";
/// A task journal is compacted past this many entries (the spec's "Size").
const MOST_ENTRIES: u64 = 2_000;

/// What the shadow knows of each task it saw.
#[derive(Debug, Default)]
pub(crate) struct Shadow(Mutex<BTreeMap<TaskId, Seen>>);

#[derive(Debug)]
struct Seen {
    /// `None`: its journal is of a newer format, left as it is.
    graph: Option<Graph>,
    /// Entries its journal holds.
    entries: u64,
    differs: bool,
}

pub(super) fn journal(task: &TaskId) -> String {
    format!("task/{}", task.0)
}

/// Looks at `task` again soon, off the caller's locks.
pub(crate) fn nudge(core: &Core, task: TaskId) {
    if let Ok(runtime) = tokio::runtime::Handle::try_current() {
        let core = core.clone();
        runtime.spawn(async move { observe(&core, &task) });
    }
}

/// [`nudge`] for the task of review item `id`'s session.
pub(crate) fn nudge_review(core: &Core, id: &crate::protocol::review::ReviewId) {
    let session = {
        let state = core.orchestration_state().lock();
        state
            .reviews
            .iter()
            .find(|r| &r.id == id)
            .map(|r| r.session.clone())
    };
    if let Some(session) = session {
        nudge_session(core, &session);
    }
}

/// [`nudge`] for the task `session` works in.
pub(super) fn nudge_session(core: &Core, session: &SessionId) {
    let task = {
        let state = core.orchestration_state().lock();
        state
            .tasks
            .iter()
            .find(|t| t.has_session(session))
            .map(|t| t.id.clone())
    };
    if let Some(task) = task {
        nudge(core, task);
    }
}

/// How one session stands, read from its live session.
struct Live {
    status: AgentStatus,
    background: bool,
    plan_wait: bool,
}

/// Writes `task`'s changes into its journal and compares.
pub(super) fn observe(core: &Core, task: &TaskId) {
    let orchestration = core.orchestration_state();
    let Some((today, graph)) = derive(core, task) else {
        return;
    };
    let store = orchestration.store.as_ref();
    let mut shadow = orchestration
        .shadow
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    let seen = shadow
        .entry(task.clone())
        .or_insert_with(|| load(store, task));
    let Some(kept) = &mut seen.graph else {
        return;
    };
    let now = crate::agents::now_ms();
    let name = journal(task);
    let mut last = 0;
    for event in kept.diff(&graph) {
        kept.apply(&event);
        last = append(store, &name, now, event).unwrap_or(last);
        seen.entries += 1;
    }
    if seen.entries > MOST_ENTRIES && last > 0 {
        let snapshot = graph::Entry {
            v: graph::VERSION,
            at_ms: now,
            event: Event::Snapshot {
                graph: kept.clone(),
            },
        };
        if let Ok(json) = serde_json::to_string(&snapshot)
            && store.journal_compact(&name, last, &json).is_ok()
        {
            seen.entries = 1;
        }
    }
    let differs = kept.working() != today;
    if differs && !seen.differs {
        let line = serde_json::json!({
            "v": graph::VERSION, "at_ms": now, "task": task.0,
            "graph_working": kept.working(), "today_working": today, "graph": kept,
        });
        let _ = store.journal_append(DIFFERENCES, &line.to_string());
    }
    seen.differs = differs;
}

fn append(store: &dyn SessionStore, journal: &str, at_ms: u64, event: Event) -> Option<u64> {
    let entry = graph::Entry {
        v: graph::VERSION,
        at_ms,
        event,
    };
    let json = serde_json::to_string(&entry).ok()?;
    store.journal_append(journal, &json).ok()
}

/// `task`'s journal as kept, read whole.
fn load(store: &dyn SessionStore, task: &TaskId) -> Seen {
    let name = journal(task);
    let mut entries = Vec::new();
    while let Ok(page) = store.journal_read(&name, entries.last().map_or(0, |(n, _)| *n), 500) {
        if page.is_empty() {
            break;
        }
        entries.extend(page);
    }
    Seen {
        graph: graph::replay(&entries),
        entries: entries.len() as u64,
        differs: false,
    }
}

/// Today's "working" for `task` and the graph made of how it stands now;
/// `None` for a task that is gone.
fn derive(core: &Core, task: &TaskId) -> Option<(bool, Graph)> {
    let (entry, reviews, setup_failed, others) = {
        let state = core.orchestration_state().lock();
        let entry = state.tasks.iter().find(|t| &t.id == task)?.clone();
        let reviews = latest_reviews(&state, &entry);
        let failed: Vec<SessionId> = entry
            .sessions()
            .filter(|s| prepare::failed(&state, s))
            .cloned()
            .collect();
        // The one agent of each task it follows.
        let others: BTreeMap<TaskId, SessionId> = state
            .tasks
            .iter()
            .filter(|t| t.solo)
            .map(|t| (t.id.clone(), t.coordinator.clone()))
            .collect();
        (entry, reviews, failed, others)
    };
    let live = |session: &SessionId| {
        core.sessions()
            .find(session, |s| {
                let status = s.status().clone();
                Live {
                    background: status == AgentStatus::Idle && s.busy(),
                    plan_wait: s.info().plan_wait_ms.is_some(),
                    status,
                }
            })
            .ok()
    };
    let after_waits = entry
        .after
        .as_ref()
        .is_some_and(|a| a.start == AfterStart::AfterKeep && !entry.after_done);
    let mut today = entry.starting().0 + entry.starting().1 > 0;
    let mut graph = Graph {
        project: Some(entry.project.clone()),
        attempt_of: entry.attempt_of.clone(),
        ended: entry.ended,
        ..Graph::default()
    };
    let mut state_of = |session: &SessionId| {
        let Some(l) = live(session) else {
            return NodeState::Stopped;
        };
        let failed = setup_failed.contains(session);
        today |= at_work_of(&l.status, l.background, l.plan_wait, failed);
        node_state(&l, failed, reviews.get(session).copied(), after_waits)
    };
    if !entry.solo {
        let lead = entry.coordinator.clone();
        let state = state_of(&lead);
        graph.lead = Some((lead, state));
    }
    for worker in &entry.workers {
        let node = Node {
            id: worker.session.0.clone(),
            name: worker.name.clone(),
            state: state_of(&worker.session),
        };
        graph.nodes.insert(node.id.clone(), node);
    }
    for name in entry.starting_names() {
        let id = format!("starting:{name}");
        graph.nodes.insert(
            id.clone(),
            Node {
                id,
                name: name.to_owned(),
                state: NodeState::Preparing,
            },
        );
    }
    graph.edges = edges(&entry, &others);
    Some((today, graph))
}

/// The edges today's links make: task after task and `Serves`.
fn edges(entry: &super::tasks::Entry, others: &BTreeMap<TaskId, SessionId>) -> Vec<Edge> {
    let mut edges = Vec::new();
    let own = (entry.solo).then(|| entry.coordinator.0.clone());
    if let Some(after) = &entry.after {
        edges.push(Edge {
            from: End {
                task: Some(after.task.clone()),
                node: others.get(&after.task).map(|s| s.0.clone()),
            },
            to: End {
                task: None,
                node: own.clone(),
            },
            kind: match after.start {
                AfterStart::OnTop => EdgeKind::BuildsOn,
                AfterStart::AfterKeep => EdgeKind::Kept,
            },
        });
    }
    if let Some(serves) = &entry.serves {
        edges.push(Edge {
            from: End {
                task: None,
                node: own,
            },
            to: End {
                task: Some(serves.task.clone()),
                node: None,
            },
            kind: EdgeKind::Answer,
        });
    }
    edges
}

/// The latest review item's state of each of `entry`'s sessions.
fn latest_reviews(state: &State, entry: &super::tasks::Entry) -> BTreeMap<SessionId, ReviewState> {
    state
        .reviews
        .iter()
        .filter(|r| entry.has_session(&r.session))
        .map(|r| (r.session.clone(), r.state))
        .collect()
}

/// A node's state from its session and its review item.
fn node_state(
    live: &Live,
    setup_failed: bool,
    review: Option<ReviewState>,
    after_waits: bool,
) -> NodeState {
    let now = match &live.status {
        AgentStatus::Stopped => NodeState::Stopped,
        _ if live.plan_wait => NodeState::Running,
        AgentStatus::Queued if after_waits => NodeState::Waiting,
        AgentStatus::Queued => NodeState::Queued,
        AgentStatus::Preparing if setup_failed => NodeState::Failed,
        AgentStatus::Preparing => NodeState::Preparing,
        AgentStatus::Starting | AgentStatus::Working => NodeState::Running,
        AgentStatus::WaitingForApproval => NodeState::Needs,
        AgentStatus::Idle if live.background => NodeState::Running,
        AgentStatus::Idle => NodeState::Finished,
        AgentStatus::Failed { .. } => NodeState::Failed,
    };
    if now.at_work() {
        return now;
    }
    match review {
        Some(ReviewState::Approved | ReviewState::PartlyApproved) => NodeState::Kept,
        Some(ReviewState::Rejected) => NodeState::Discarded,
        Some(ReviewState::Open | ReviewState::Published) => NodeState::Review,
        None => now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn live(status: AgentStatus) -> Live {
        Live {
            status,
            background: false,
            plan_wait: false,
        }
    }

    #[test]
    fn a_node_at_work_stays_at_work_whatever_its_review() {
        let open = Some(ReviewState::Open);
        assert_eq!(
            node_state(&live(AgentStatus::Working), false, open, false),
            NodeState::Running
        );
        assert_eq!(
            node_state(&live(AgentStatus::Idle), false, open, false),
            NodeState::Review
        );
        assert_eq!(
            node_state(
                &live(AgentStatus::Idle),
                false,
                Some(ReviewState::Approved),
                false
            ),
            NodeState::Kept
        );
        assert_eq!(
            node_state(&live(AgentStatus::Queued), false, None, true),
            NodeState::Waiting
        );
        assert_eq!(
            node_state(&live(AgentStatus::Preparing), true, None, false),
            NodeState::Failed
        );
    }

    /// The graph's states agree with today's rule on every case of the
    /// window's table, except a task waiting for another's Keep, which
    /// the graph does not count as working (the spec's `waiting`).
    #[test]
    fn node_states_meet_the_window_s_table() {
        #[derive(serde::Deserialize)]
        struct Case {
            status: String,
            background: bool,
            plan_wait: bool,
            setup_failed: bool,
            at_work: bool,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../../docs/specs/flow-state.cases.json"))
                .unwrap_or_default();
        assert!(cases.len() > 10);
        for c in cases {
            let status = match c.status.as_str() {
                "failed" => AgentStatus::Failed {
                    message: "x".into(),
                },
                other => serde_json::from_value(serde_json::json!({ "state": other }))
                    .unwrap_or_else(|e| panic!("{other}: {e}")),
            };
            let l = Live {
                status,
                background: c.background,
                plan_wait: c.plan_wait,
            };
            assert_eq!(
                node_state(&l, c.setup_failed, None, false).at_work(),
                c.at_work,
                "{} background {} plan_wait {} setup_failed {}",
                c.status,
                c.background,
                c.plan_wait,
                c.setup_failed
            );
        }
    }
}
