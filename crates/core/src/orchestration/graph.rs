//! A task as a graph of nodes and edges, kept as a journal of changes
//! (ADR 0042, `docs/specs/task-graph.md`). Stage 2 runs it in the shadow:
//! [`super::shadow`] writes today's tasks into it and compares; nothing
//! acts on it yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::protocol::agents::SessionId;
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;

/// The journal format's version. A journal with a newer one is left as it
/// is (the spec's "Versions").
pub(super) const VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum NodeState {
    Waiting,
    Queued,
    Preparing,
    Running,
    Needs,
    Finished,
    Review,
    Kept,
    Discarded,
    Failed,
    Stopped,
}

impl NodeState {
    /// Whether the node is at work: the spec's queued..running.
    pub(super) fn at_work(self) -> bool {
        matches!(
            self,
            Self::Queued | Self::Preparing | Self::Running | Self::Needs
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Node {
    /// Its session, or `starting:<name>` while it is being set up.
    pub(super) id: String,
    pub(super) name: String,
    pub(super) state: NodeState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum EdgeKind {
    BuildsOn,
    Answer,
    Kept,
}

/// One end of an edge: a node of this task (`task` none), a node of
/// another task, or another task as a whole (`node` none: today's `Serves`
/// does not say which of its agents asked).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct End {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) task: Option<TaskId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) node: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Edge {
    pub(super) from: End,
    pub(super) to: End,
    pub(super) kind: EdgeKind,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Graph {
    pub(super) project: Option<ProjectId>,
    /// The lead and its state; none for a task of one agent.
    pub(super) lead: Option<(SessionId, NodeState)>,
    pub(super) attempt_of: Option<TaskId>,
    pub(super) nodes: BTreeMap<String, Node>,
    pub(super) edges: Vec<Edge>,
    pub(super) ended: bool,
}

/// One change of a task, as its journal keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub(super) enum Event {
    Started {
        project: ProjectId,
        #[serde(default)]
        attempt_of: Option<TaskId>,
    },
    Lead {
        lead: Option<(SessionId, NodeState)>,
    },
    Node {
        node: Node,
    },
    NodeGone {
        id: String,
    },
    Edges {
        edges: Vec<Edge>,
    },
    Ended {
        ended: bool,
    },
    /// The whole graph, in place of the entries before it.
    Snapshot {
        graph: Graph,
    },
}

/// A journal entry: the format's version and the change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Entry {
    pub(super) v: u32,
    pub(super) at_ms: u64,
    #[serde(flatten)]
    pub(super) event: Event,
}

impl Graph {
    pub(super) fn apply(&mut self, event: &Event) {
        match event {
            Event::Started {
                project,
                attempt_of,
            } => {
                self.project = Some(project.clone());
                self.attempt_of.clone_from(attempt_of);
            }
            Event::Lead { lead } => self.lead.clone_from(lead),
            Event::Node { node } => {
                self.nodes.insert(node.id.clone(), node.clone());
            }
            Event::NodeGone { id } => {
                self.nodes.remove(id);
            }
            Event::Edges { edges } => self.edges.clone_from(edges),
            Event::Ended { ended } => self.ended = *ended,
            Event::Snapshot { graph } => *self = graph.clone(),
        }
    }

    /// The changes that turn `self` into `to`.
    pub(super) fn diff(&self, to: &Self) -> Vec<Event> {
        let mut events = Vec::new();
        if (&self.project, &self.attempt_of) != (&to.project, &to.attempt_of)
            && let Some(project) = &to.project
        {
            events.push(Event::Started {
                project: project.clone(),
                attempt_of: to.attempt_of.clone(),
            });
        }
        if self.lead != to.lead {
            events.push(Event::Lead {
                lead: to.lead.clone(),
            });
        }
        for (id, node) in &to.nodes {
            if self.nodes.get(id) != Some(node) {
                events.push(Event::Node { node: node.clone() });
            }
        }
        for id in self.nodes.keys().filter(|id| !to.nodes.contains_key(*id)) {
            events.push(Event::NodeGone { id: id.clone() });
        }
        if self.edges != to.edges {
            events.push(Event::Edges {
                edges: to.edges.clone(),
            });
        }
        if self.ended != to.ended {
            events.push(Event::Ended { ended: to.ended });
        }
        events
    }

    /// Whether any of it is at work: the task's phase `working`.
    pub(super) fn working(&self) -> bool {
        self.lead.as_ref().is_some_and(|(_, s)| s.at_work())
            || self.nodes.values().any(|n| n.state.at_work())
    }
}

/// The graph its journal's entries make, and how many entries it read;
/// `None` when an entry is of a newer format or cannot be read, so the
/// journal is left as it is.
pub(super) fn replay(entries: &[(u64, String)]) -> Option<Graph> {
    let mut graph = Graph::default();
    for (_, json) in entries {
        let entry: Entry = serde_json::from_str(json).ok()?;
        if entry.v > VERSION {
            return None;
        }
        graph.apply(&entry.event);
    }
    Some(graph)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, state: NodeState) -> Node {
        Node {
            id: id.into(),
            name: id.into(),
            state,
        }
    }

    fn entries(events: &[Event], v: u32) -> Vec<(u64, String)> {
        (1u64..)
            .zip(events)
            .map(|(n, event)| {
                let entry = Entry {
                    v,
                    at_ms: 0,
                    event: event.clone(),
                };
                (n, serde_json::to_string(&entry).expect("json"))
            })
            .collect()
    }

    #[test]
    fn the_diff_replayed_makes_the_same_graph() {
        let old = Graph::default();
        let mut new = Graph {
            project: Some(ProjectId("p".into())),
            lead: Some((SessionId("lead".into()), NodeState::Running)),
            ..Graph::default()
        };
        new.nodes.insert("a".into(), node("a", NodeState::Running));
        new.nodes.insert("b".into(), node("b", NodeState::Waiting));
        new.edges.push(Edge {
            from: End {
                task: None,
                node: Some("a".into()),
            },
            to: End {
                task: None,
                node: Some("b".into()),
            },
            kind: EdgeKind::BuildsOn,
        });
        let mut later = new.clone();
        later.nodes.remove("b");
        later.nodes.insert("a".into(), node("a", NodeState::Review));
        later.ended = true;

        let mut events = old.diff(&new);
        events.extend(new.diff(&later));
        assert_eq!(replay(&entries(&events, VERSION)), Some(later.clone()));
        assert!(later.diff(&later).is_empty());
        // A snapshot stands for everything before it.
        let snap = [Event::Snapshot {
            graph: later.clone(),
        }];
        assert_eq!(replay(&entries(&snap, VERSION)), Some(later));
    }

    #[test]
    fn a_newer_format_is_left_alone() {
        let events = [Event::Ended { ended: true }];
        assert_eq!(replay(&entries(&events, VERSION + 1)), None);
        assert_eq!(replay(&[(1, "not json".into())]), None);
    }

    #[test]
    fn a_task_works_while_its_lead_or_a_node_is_at_work() {
        let mut graph = Graph::default();
        assert!(!graph.working());
        graph.nodes.insert("a".into(), node("a", NodeState::Review));
        assert!(!graph.working());
        graph.lead = Some((SessionId("l".into()), NodeState::Needs));
        assert!(graph.working());
        graph.lead = None;
        graph.nodes.insert("b".into(), node("b", NodeState::Queued));
        assert!(graph.working());
    }
}
