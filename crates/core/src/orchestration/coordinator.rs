//! The Coordinator conversation of each project (`coordinator.*`): the
//! person's messages and the tasks they started, saved with the tasks.

use serde::{Deserialize, Serialize};

use super::Result;
use crate::Core;
use crate::agents::now_ms;
use crate::protocol::agents::SessionId;
use crate::protocol::audit::DecidedBy;
use crate::protocol::context::ContextItem;
use crate::protocol::coordinator::{
    CoordinatorEvent, CoordinatorRequest, CoordinatorResponse, Decides, Entry, Said, Thread,
};
use crate::protocol::orchestration::{Task, TaskId};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, OkResponse, Response};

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
    /// The person's lines the Coordinator is answering now.
    #[serde(skip)]
    answering: Vec<u64>,
    /// The Coordinator's kept conversation (ADR 0028); `None` before the
    /// first answer and after the person starts over.
    kept: Option<Kept>,
}

/// The Coordinator's one conversation of a project (ADR 0028).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Kept {
    /// The agent's id of the conversation, to go on with.
    pub(super) id: String,
    /// The Claude account it runs with; `None` for the project's.
    pub(super) account: Option<String>,
    /// How many tokens of context its last turn read.
    pub(super) context: u64,
    /// When its last turn ended.
    pub(super) at_ms: u64,
    /// The person's line its last turn answered: later lines are new to it.
    pub(super) seen: u64,
}

impl Log {
    /// The person's lines that Ovra quit before answering: each gets a line
    /// saying so, as nobody works on them any more.
    pub(super) fn close_unanswered(&mut self, at_ms: u64) {
        let answered: std::collections::BTreeSet<u64> = self
            .entries
            .iter()
            .filter_map(|e| e.said.reply_to())
            .collect();
        let open: Vec<u64> = self
            .entries
            .iter()
            .filter(|e| matches!(e.said, Said::You { .. }) && !answered.contains(&e.id))
            .map(|e| e.id)
            .collect();
        for reply_to in open {
            let said = Said::NotStarted {
                reply_to,
                message: "Ovra closed before the Coordinator answered; send it again".into(),
            };
            self.add(said, at_ms);
        }
    }

    /// The lead of `task` if the Coordinator started it.
    pub(super) fn started(&self, task: &TaskId) -> Option<SessionId> {
        self.entries.iter().find_map(|e| match &e.said {
            Said::Started {
                task: t, session, ..
            } if t == task => Some(session.clone()),
            _ => None,
        })
    }

    /// Whether the stopped task led by `session` was started again as a
    /// new task: never twice, across restarts too.
    pub(super) fn started_again(&self, session: &SessionId) -> bool {
        self.entries.iter().any(
            |e| matches!(&e.said, Said::Started { again: Some(again), .. } if again == session),
        )
    }

    /// What the person attached with `@` to the line that started the
    /// task led by `session`.
    pub(super) fn attached(&self, session: &SessionId) -> Vec<ContextItem> {
        let asked = self.entries.iter().find_map(|e| match &e.said {
            Said::Started {
                reply_to,
                session: s,
                ..
            } if s == session => Some(*reply_to),
            _ => None,
        });
        self.entries
            .iter()
            .find_map(|e| match &e.said {
                Said::You { context, .. } if Some(e.id) == asked => Some(context.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// The tasks the Coordinator started, oldest first.
    pub(super) fn started_tasks(&self) -> Vec<TaskId> {
        tasks_in(&self.entries)
    }

    /// The tasks the Coordinator started since the person last started
    /// the conversation over, oldest first: the ones it still talks about.
    pub(super) fn started_since_fresh(&self) -> Vec<TaskId> {
        tasks_in(since_fresh(&self.entries))
    }

    fn unread(&self) -> u32 {
        let count = self
            .entries
            .iter()
            .filter(|e| e.id > self.read && e.said.is_news())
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

pub(crate) fn handle(core: &Core, request: CoordinatorRequest, by: &DecidedBy) -> Result<Response> {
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
                    answering: log.map(|l| l.answering.clone()).unwrap_or_default(),
                    decides: decides(core, &project),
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
                let answering = log.answering.clone();
                orchestration.save(&state);
                drop(state);
                core.emit(CoordinatorEvent::Message {
                    project,
                    entry: None,
                    removed: None,
                    unread: 0,
                    answering,
                });
            }
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::Send {
            project,
            text,
            context,
            agent,
            model,
            levels,
            access,
            account,
        } => {
            core.project_store().get(&project)?;
            crate::agents::check_text(&text)?;
            let phone = matches!(by, DecidedBy::Phone { .. });
            // From a phone: the project's level below Bypass, whatever it
            // asks, and the project's account (which one is billed is
            // chosen at the computer).
            let access = if phone {
                phone_access(core, &project, by)
            } else {
                access
            };
            let account = if phone { None } else { account };
            let said = Said::You {
                text: text.clone(),
                context: context.clone(),
            };
            let reply_to = say(core, &project, said);
            let message = super::answer::Message {
                project,
                reply_to,
                text,
                context,
                agent,
                levels: levels.with_model(model),
                access,
                account,
                phone,
            };
            let core = core.downgrade();
            tokio::spawn(async move { super::answer::reply(&core, message).await });
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::StartOver { project } => {
            core.project_store().get(&project)?;
            let fresh = {
                let orchestration = core.orchestration_state();
                let state = orchestration.lock();
                state
                    .coordinator
                    .get(&project)
                    .and_then(|l| l.entries.last())
                    .is_some_and(|e| !matches!(e.said, Said::Fresh))
            };
            if fresh {
                say(core, &project, Said::Fresh);
            }
            // Starting over forgets: the next answer starts a conversation.
            set_kept(core, &project, None);
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::SetDecides { project, decides } => {
            core.project_store().get(&project)?;
            crate::agents::change_settings(core.project_store(), |s| {
                match decides {
                    Decides::Balanced => s.decides.remove(&project),
                    other => s.decides.insert(project.clone(), other),
                };
                Ok(())
            })?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::Start { project, reply_to } => {
            core.project_store().get(&project)?;
            let access = if matches!(by, DecidedBy::Phone { .. }) {
                phone_access(core, &project, by)
            } else {
                None
            };
            start(core, &project, reply_to, access)?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::NotNow { project, reply_to } => {
            core.project_store().get(&project)?;
            not_now(core, &project, reply_to)?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::UndoStartOver { project, id } => {
            core.project_store().get(&project)?;
            let orchestration = core.orchestration_state();
            let mut state = orchestration.lock();
            let Some(log) = state.coordinator.get_mut(&project) else {
                return Ok(Response::Ok(OkResponse::Ok));
            };
            let before = log.entries.len();
            log.entries
                .retain(|e| !(e.id == id && matches!(e.said, Said::Fresh)));
            if log.entries.len() == before {
                return Ok(Response::Ok(OkResponse::Ok));
            }
            // The earlier lines count again: a new conversation reads them.
            log.kept = None;
            let (unread, answering) = (log.unread(), log.answering.clone());
            orchestration.save(&state);
            drop(state);
            core.emit(CoordinatorEvent::Message {
                project,
                entry: None,
                removed: Some(id),
                unread,
                answering,
            });
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

/// The level of a task a phone starts: the project's, never Bypass (ADR
/// 0032, item 19). `None` for a request from the computer.
fn phone_access(core: &Core, project: &ProjectId, by: &DecidedBy) -> Option<AccessLevel> {
    if !matches!(by, DecidedBy::Phone { .. }) {
        return None;
    }
    let level = core
        .project_store()
        .policy(project)
        .map(|p| crate::policy::access::level(&p))
        // In doubt, the level that asks.
        .unwrap_or(AccessLevel::AskFirst);
    Some(crate::companion::capped(level, core.on_remote_machine()))
}

/// The tasks started in `entries`, oldest first.
fn tasks_in(entries: &[Entry]) -> Vec<TaskId> {
    let mut tasks = Vec::new();
    for entry in entries {
        if let Said::Started { task, .. } = &entry.said
            && !tasks.contains(task)
        {
            tasks.push(task.clone());
        }
    }
    tasks
}

/// The lines after the last [`Said::Fresh`]: the conversation as it goes on now.
pub(super) fn since_fresh(entries: &[Entry]) -> &[Entry] {
    let start = entries
        .iter()
        .rposition(|e| matches!(e.said, Said::Fresh))
        .map_or(0, |at| at + 1);
    &entries[start..]
}

/// `project`'s conversation so far, oldest first.
pub(super) fn entries(core: &Core, project: &ProjectId) -> Vec<Entry> {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state
        .coordinator
        .get(project)
        .map(|l| l.entries.clone())
        .unwrap_or_default()
}

/// The person's latest line whose task the Coordinator proposed and that
/// has not started yet ([`Said::Proposed`]).
pub(super) fn proposed(core: &Core, project: &ProjectId) -> Option<u64> {
    let entries = entries(core, project);
    since_fresh(&entries)
        .iter()
        .rev()
        .find_map(|e| match e.said {
            Said::Proposed { reply_to }
                if !started_for(&entries, reply_to) && !declined_for(&entries, reply_to) =>
            {
                Some(reply_to)
            }
            _ => None,
        })
}

/// Whether the person said "Not now" to the task proposed for `reply_to`.
fn declined_for(entries: &[Entry], reply_to: u64) -> bool {
    entries.iter().any(
        |e| matches!(&e.said, Said::NotStarted { reply_to: r, message } if *r == reply_to && message == NOT_NOW),
    )
}

/// The line "Not now" leaves: the proposed task waits no more, and Start on it still starts it.
pub(crate) const NOT_NOW: &str = "Not started: you said not now.";

/// The person's "Not now" on the task proposed for their line `reply_to`.
fn not_now(core: &Core, project: &ProjectId, reply_to: u64) -> Result<()> {
    let entries = entries(core, project);
    let proposed = entries
        .iter()
        .any(|e| matches!(e.said, Said::Proposed { reply_to: r } if r == reply_to));
    if !proposed || started_for(&entries, reply_to) || declined_for(&entries, reply_to) {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::Conflict,
            "nothing waits to start for that line",
        ));
    }
    say(
        core,
        project,
        Said::NotStarted {
            reply_to,
            message: NOT_NOW.into(),
        },
    );
    Ok(())
}

fn started_for(entries: &[Entry], reply_to: u64) -> bool {
    entries
        .iter()
        .any(|e| matches!(e.said, Said::Started { reply_to: r, .. } if r == reply_to))
}

/// Starts, in the background, the task proposed for the person's line
/// `reply_to`: once, and only one that was proposed.
pub(super) fn start(
    core: &Core,
    project: &ProjectId,
    reply_to: u64,
    access: Option<AccessLevel>,
) -> Result<()> {
    let entries = entries(core, project);
    let proposed = entries
        .iter()
        .any(|e| matches!(e.said, Said::Proposed { reply_to: r } if r == reply_to));
    let asked = entries.iter().find_map(|e| match &e.said {
        Said::You { text, context } if e.id == reply_to => Some((text.clone(), context.clone())),
        _ => None,
    });
    let Some((text, context)) = asked.filter(|_| proposed && !started_for(&entries, reply_to))
    else {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::Conflict,
            "nothing waits to start for that line",
        ));
    };
    let (core, project) = (core.downgrade(), project.clone());
    tokio::spawn(async move {
        let Some(core) = core.upgrade() else { return };
        // Assumption: the box's choices of that message are not kept; the
        // task starts with the project's defaults, below Bypass from a
        // phone.
        let with = super::tasks::Split {
            agent: Default::default(),
            levels: Default::default(),
            access,
            account: None,
        };
        let task = super::tasks::start_split(&core, project.clone(), text, &context, with).await;
        started(&core, &project, reply_to, &task, None);
    });
    Ok(())
}

/// The Coordinator's kept conversation of `project`.
pub(super) fn kept(core: &Core, project: &ProjectId) -> Option<Kept> {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state.coordinator.get(project).and_then(|l| l.kept.clone())
}

/// Keeps (or with `None` forgets) the Coordinator's conversation of `project`.
pub(super) fn set_kept(core: &Core, project: &ProjectId, kept: Option<Kept>) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    if log.kept != kept {
        log.kept = kept;
        orchestration.save(&state);
    }
}

/// How much `project`'s Coordinator decides alone (ADR 0028).
pub(crate) fn decides(core: &Core, project: &ProjectId) -> Decides {
    core.project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.decides.get(project).copied())
        .unwrap_or_default()
}

/// Adds a line to `project`'s conversation, tells the front ends, and
/// answers the line's id. A person's line sent with `coordinator.send` is
/// answered from now on; an answer ends that.
pub(super) fn say(core: &Core, project: &ProjectId, said: Said) -> u64 {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    let answered = said.reply_to();
    let sent = matches!(said, Said::You { .. });
    let entry = log.add(said, now_ms());
    match answered {
        Some(answered) => log.answering.retain(|id| *id != answered),
        None if sent => log.answering.push(entry.id),
        None => {}
    }
    let answering = log.answering.clone();
    let unread = log.unread();
    orchestration.save(&state);
    drop(state);
    let id = entry.id;
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: Some(entry),
        removed: None,
        unread,
        answering,
    });
    id
}

/// Ends answering the person's line `id` with no line of its own: the
/// line that follows says it, as a started task's line does for a short
/// yes. Ovra's own words would be English in the person's conversation.
pub(super) fn answered_by_what_follows(core: &Core, project: &ProjectId, id: u64) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    log.answering.retain(|a| *a != id);
    let answering = log.answering.clone();
    let unread = log.unread();
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: None,
        removed: None,
        unread,
        answering,
    });
}

/// The Coordinator's answer to the person's line `reply_to`: how starting
/// its task went. `again`: the stopped task, by its session, it starts again.
pub(super) fn started(
    core: &Core,
    project: &ProjectId,
    reply_to: u64,
    result: &Result<Task>,
    again: Option<SessionId>,
) {
    // A solo task has no coordinator: its one worker is the task.
    let session = result.as_ref().map(|task| {
        let session = task.coordinator.clone();
        (
            task,
            session.or_else(|| task.workers.first().map(|w| w.session.clone())),
        )
    });
    let said = match session {
        Ok((task, Some(session))) => Said::Started {
            reply_to,
            task: task.id.clone(),
            session,
            again,
        },
        Ok((_, None)) => Said::NotStarted {
            reply_to,
            message: "The task started without an agent".into(),
        },
        Err(error) => Said::NotStarted {
            reply_to,
            message: error.message.clone(),
        },
    };
    let task = match &said {
        Said::Started { task, .. } => Some(task.clone()),
        _ => None,
    };
    say(core, project, said);
    // It may have settled already, before this line made it followed.
    if let Some(task) = task {
        super::lead::changed(core, &task);
    }
}

/// Forgets the conversations of projects that were removed; a store that
/// cannot answer now keeps them.
pub(super) fn retain(core: &Core, logs: &mut std::collections::BTreeMap<ProjectId, Log>) {
    logs.retain(|project, _| {
        !matches!(core.project_store().get(project), Err(e) if e.code == ErrorCode::NotFound)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_lines_are_kept_and_unread_counts_replies_after_the_last_read() {
        let mut log = Log::default();
        let reply = |reply_to| Said::NotStarted {
            reply_to,
            message: "no".into(),
        };
        for n in 0..KEPT as u64 {
            log.add(you("x"), n);
        }
        log.add(reply(1), 0);
        log.add(reply(2), 0);
        assert_eq!((log.entries.len(), log.entries[0].id), (KEPT, 3));
        assert_eq!(log.unread(), 2);
        log.read = log.made;
        log.add(reply(3), 0);
        assert_eq!(log.unread(), 1);
    }

    #[test]
    fn a_line_left_unanswered_when_ovra_quit_says_so_once() {
        let mut log = Log::default();
        let asked = log.add(you("x"), 0).id;
        let answered = log.add(you("y"), 0).id;
        log.add(
            Said::Reply {
                reply_to: answered,
                text: "z".into(),
            },
            0,
        );
        log.close_unanswered(5);
        log.close_unanswered(6);
        let closing: Vec<_> = log
            .entries
            .iter()
            .filter(|e| matches!(e.said, Said::NotStarted { .. }))
            .map(|e| (e.said.reply_to(), e.at_ms))
            .collect();
        assert_eq!(closing, [(Some(asked), 5)]);
    }

    fn you(text: &str) -> Said {
        Said::You {
            text: text.into(),
            context: Vec::new(),
        }
    }

    #[test]
    fn a_task_started_again_and_the_person_s_attachments_are_found_in_the_log() {
        let mut log = Log::default();
        let item = crate::protocol::context::ContextItem {
            what: crate::protocol::context::ContextWhat::File {
                path: "src/a.rs".into(),
            },
            confirmed: false,
        };
        let asked = log
            .add(
                Said::You {
                    text: "fix it".into(),
                    context: vec![item.clone()],
                },
                0,
            )
            .id;
        let started = |session: &str, again: Option<&str>| Said::Started {
            reply_to: asked,
            task: crate::protocol::orchestration::TaskId("t1".into()),
            session: SessionId(session.into()),
            again: again.map(|s| SessionId(s.into())),
        };
        log.add(started("s1", None), 0);
        log.add(started("s2", Some("s1")), 0);
        assert!(log.started_again(&SessionId("s1".into())));
        assert!(!log.started_again(&SessionId("s2".into())));
        assert_eq!(log.attached(&SessionId("s1".into())), [item]);
        assert!(log.attached(&SessionId("s9".into())).is_empty());
    }
}
