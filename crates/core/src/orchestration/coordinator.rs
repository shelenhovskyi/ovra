//! The Coordinator conversation of each project (`coordinator.*`): the
//! person's messages and the tasks they started, saved with the tasks.

use serde::{Deserialize, Serialize};

use super::Result;
use crate::Core;
use crate::agents::now_ms;
use crate::protocol::coordinator::{
    CoordinatorEvent, CoordinatorRequest, CoordinatorResponse, Entry, Said, Thread,
};
use crate::protocol::orchestration::Task;
use crate::protocol::projects::ProjectId;
use crate::protocol::{OkResponse, Response};

/// How many lines a project keeps; older ones are dropped.
const KEPT: usize = 500;

/// One project's conversation as saved.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Log {
    entries: Vec<Entry>,
    made: u64,
    /// The last line the person saw.
    read: u64,
}

impl Log {
    fn unread(&self) -> u32 {
        let count = self
            .entries
            .iter()
            .filter(|e| e.id > self.read && e.said.is_reply())
            .count();
        u32::try_from(count).unwrap_or(u32::MAX)
    }

    fn add(&mut self, said: Said, at_ms: u64) -> Entry {
        self.made += 1;
        let entry = Entry {
            id: self.made,
            at_ms,
            said,
        };
        self.entries.push(entry.clone());
        if self.entries.len() > KEPT {
            self.entries.drain(..self.entries.len() - KEPT);
        }
        entry
    }
}

pub(crate) fn handle(core: &Core, request: CoordinatorRequest) -> Result<Response> {
    match request {
        CoordinatorRequest::History { project } => {
            core.project_store().get(&project)?;
            let orchestration = core.orchestration_state();
            let state = orchestration.lock();
            let log = state.coordinator.get(&project);
            Ok(Response::Coordinator(CoordinatorResponse::History(
                Thread {
                    entries: log.map(|l| l.entries.clone()).unwrap_or_default(),
                    unread: log.map_or(0, Log::unread),
                },
            )))
        }
        CoordinatorRequest::Read { project } => {
            core.project_store().get(&project)?;
            let orchestration = core.orchestration_state();
            let mut state = orchestration.lock();
            if let Some(log) = state.coordinator.get_mut(&project)
                && log.read < log.made
            {
                log.read = log.made;
                orchestration.save(&state);
                core.emit(CoordinatorEvent::Message {
                    project,
                    entry: None,
                    unread: 0,
                });
            }
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

/// Adds a line to `project`'s conversation and tells the front ends.
pub(super) fn say(core: &Core, project: &ProjectId, said: Said) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    let entry = log.add(said, now_ms());
    let unread = log.unread();
    orchestration.save(&state);
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: Some(entry),
        unread,
    });
}

/// The Coordinator's line for how starting the person's message went.
pub(super) fn started(core: &Core, project: &ProjectId, result: &Result<Task>) {
    let said = match result {
        Ok(task) => {
            // A solo task has no coordinator: its one worker is the task.
            let Some(session) = task
                .coordinator
                .clone()
                .or_else(|| task.workers.first().map(|w| w.session.clone()))
            else {
                return;
            };
            Said::Started {
                task: task.id.clone(),
                session,
            }
        }
        Err(error) => Said::NotStarted {
            message: error.message.clone(),
        },
    };
    say(core, project, said);
}

/// Forgets the conversations of projects that are gone.
pub(super) fn retain(core: &Core, logs: &mut std::collections::BTreeMap<ProjectId, Log>) {
    logs.retain(|project, _| core.project_store().get(project).is_ok());
}
