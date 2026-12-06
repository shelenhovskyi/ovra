//! A project's compose containers as sources of its log
//! (`docs/specs/logs.md`, containers): watched from the first time anyone
//! reads the project's log, one source per container, labelled by its
//! service. They are the project's own sources: tasks that work in a copy
//! of their own do not see them.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use super::NewSource;
use crate::Core;
use crate::core::WeakCore;
use crate::protocol::logs::{LogLevel, LogSourceKind};
use crate::protocol::projects::ProjectId;
use crate::services::{ContainerInfo, ContainerSink};

/// How long a project whose containers could not be watched (no docker)
/// waits before the next try.
const RETRY: Duration = Duration::from_secs(300);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug)]
pub(super) enum Watch {
    On,
    Refused(Instant),
}

/// Starts watching `project`'s containers, unless they are watched or
/// docker refused a while ago.
pub(super) fn watch(core: &Core, project: &ProjectId) {
    {
        let mut watched = lock(&core.logs().containers);
        match watched.get(project) {
            Some(Watch::On) => return,
            Some(Watch::Refused(at)) if at.elapsed() < RETRY => return,
            _ => {}
        }
        watched.insert(project.clone(), Watch::On);
    }
    let Ok(root) = core.root(project) else {
        lock(&core.logs().containers).remove(project);
        return;
    };
    let sink = Arc::new(Sink {
        core: core.downgrade(),
        project: project.clone(),
        live: Mutex::new(BTreeSet::new()),
        known: Mutex::new(BTreeSet::new()),
    });
    if core.containers().watch(&root, sink).is_err() {
        let refused = Watch::Refused(Instant::now());
        lock(&core.logs().containers).insert(project.clone(), refused);
    }
}

#[derive(Debug)]
struct Sink {
    core: WeakCore,
    project: ProjectId,
    /// Containers whose sources are live.
    live: Mutex<BTreeSet<String>>,
    /// Every container that had a source: a stopped one's last lines may
    /// come after the list said it stopped.
    known: Mutex<BTreeSet<String>>,
}

impl Sink {
    fn source(&self, container: &ContainerInfo) -> NewSource {
        let label = if container.service.is_empty() {
            container.name.clone()
        } else {
            container.service.clone()
        };
        NewSource {
            project: self.project.clone(),
            session: None,
            kind: LogSourceKind::Container,
            key: container.name.clone(),
            label,
        }
    }
}

impl ContainerSink for Sink {
    fn containers(&self, list: Vec<ContainerInfo>) {
        let Some(core) = self.core.upgrade() else {
            return;
        };
        let logs = core.logs();
        let mut live = lock(&self.live);
        let running: BTreeMap<&str, &ContainerInfo> = list
            .iter()
            .filter(|c| c.running)
            .map(|c| (c.name.as_str(), c))
            .collect();
        for gone in live.iter().filter(|n| !running.contains_key(n.as_str())) {
            let id = NewSource {
                project: self.project.clone(),
                session: None,
                kind: LogSourceKind::Container,
                key: gone.clone(),
                label: String::new(),
            }
            .id();
            logs.push(&id, Some(LogLevel::Info), "Stopped");
            logs.end(&id);
        }
        live.retain(|n| running.contains_key(n.as_str()));
        for (name, container) in running {
            if live.insert(name.to_owned()) {
                lock(&self.known).insert(name.to_owned());
                logs.add(self.source(container), None);
            }
        }
    }

    fn output(&self, name: &str, line: String) {
        let Some(core) = self.core.upgrade() else {
            return;
        };
        if !lock(&self.known).contains(name) {
            return;
        }
        let id = NewSource {
            project: self.project.clone(),
            session: None,
            kind: LogSourceKind::Container,
            key: name.to_owned(),
            label: String::new(),
        }
        .id();
        core.logs().push(&id, None, &line);
    }
}
