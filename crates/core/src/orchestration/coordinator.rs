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
    CoordinatorEvent, CoordinatorRequest, CoordinatorResponse, Decides, Entry, MemoryKind, Note,
    Said, Thread,
};
use crate::protocol::orchestration::{Task, TaskId};
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, OkResponse, Response};

/// How many lines a project keeps; older ones are dropped.
const KEPT: usize = 500;

/// How many notes a project keeps; the oldest go first (ADR 0034).
const NOTES: usize = 60;

/// The longest note, in characters.
pub(super) const NOTE_CHARS: usize = 200;

/// The id of the project's last Coordinator line, 0 before the first: a
/// person's `!` command shows after it.
pub(crate) fn last_line(core: &Core, project: &ProjectId) -> u64 {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state.coordinator.get(project).map_or(0, |log| log.made)
}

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
    /// When the person last read it, in ms since the Unix epoch.
    read_at_ms: u64,
    /// What the Coordinator remembers (ADR 0034), oldest first.
    notes: Vec<Note>,
    notes_made: u64,
    /// How often the person ended the kept conversation (start over, a
    /// note edited or forgotten): an answer that began before keeps none.
    #[serde(skip)]
    resets: u64,
    /// The person's reactions to its lines it has not heard of yet: the
    /// line, the emoji and the note (`docs/specs/reactions.md`); an edit
    /// of the person's line has no emoji (`docs/specs/edit-message.md`).
    reacted: Vec<(u64, String, String)>,
    /// The Claude account of the person's last message from the computer
    /// (the box's choice); `None` for the project's.
    account: Option<String>,
    /// The person's lines sent to the Coordinator and not answered yet, by
    /// line: a restart sends each again once ([`send_again`]).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    waiting: std::collections::BTreeMap<u64, Waiting>,
    /// What the project keeps for later (ADR 0039), in the person's order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(super) later: Vec<crate::protocol::coordinator::LaterItem>,
    pub(super) later_made: u64,
    /// Items dropped since Ovra started, with where each stood: Undo
    /// brings one back ([`super::later`]).
    #[serde(skip)]
    pub(super) later_dropped: Vec<(usize, crate::protocol::coordinator::LaterItem)>,
}

/// A person's line that waits for the Coordinator's answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Waiting {
    message: super::answer::Message,
    /// A restart found it unanswered and sends it again; a second one says
    /// it was not answered instead, so a line that closes Ovra never loops.
    #[serde(default)]
    again: bool,
    /// Sent again since this start.
    #[serde(skip)]
    sent: bool,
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
    /// The person's lines that Ovra quit before answering. One sent to the
    /// Coordinator goes to it again once, after the start
    /// ([`send_again`]): the person does not send it twice. Any other, or
    /// one a restart already sent again, gets a line saying so, as nobody
    /// works on it any more.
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
        self.waiting.retain(|line, _| open.contains(line));
        for reply_to in open {
            if let Some(waiting) = self.waiting.get_mut(&reply_to)
                && !waiting.again
            {
                waiting.again = true;
                continue;
            }
            self.waiting.remove(&reply_to);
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

    /// The notes since the person last started over, oldest first.
    pub(super) fn notes(&self) -> Vec<Note> {
        let fresh = self
            .entries
            .iter()
            .rev()
            .find(|e| matches!(e.said, Said::Fresh))
            .map_or(0, |e| e.id);
        self.notes
            .iter()
            .filter(|n| n.line > fresh)
            .cloned()
            .collect()
    }

    /// Keeps a note the Coordinator wrote while answering `from` and the
    /// line that says so.
    fn remember(
        &mut self,
        kind: MemoryKind,
        subject: Option<&str>,
        text: &str,
        from: u64,
        at_ms: u64,
    ) -> Entry {
        let text = cut_note(text);
        self.notes_made += 1;
        let id = self.notes_made;
        let entry = self.add(
            Said::Remembered {
                note: id,
                text: text.clone(),
            },
            at_ms,
        );
        self.notes.push(Note {
            id,
            kind,
            text,
            at_ms,
            line: entry.id,
            from: Some(from),
            subject: subject.and_then(cut_subject),
        });
        if self.notes.len() > NOTES {
            self.notes.drain(..self.notes.len() - NOTES);
        }
        entry
    }

    fn add(&mut self, said: Said, at_ms: u64) -> Entry {
        self.made += 1;
        let entry = Entry {
            id: self.made,
            at_ms,
            said,
            reactions: Vec::new(),
        };
        self.entries.push(entry.clone());
        if self.entries.len() > KEPT {
            let gone = self.entries.len() - KEPT;
            // A start over that leaves the kept lines still hides the
            // notes before it: they go with it (ADR 0034).
            if let Some(fresh) = self.entries[..gone]
                .iter()
                .rev()
                .find(|e| matches!(e.said, Said::Fresh))
            {
                let fresh = fresh.id;
                self.notes.retain(|n| n.line > fresh);
            }
            self.entries.drain(..gone);
        }
        entry
    }
}

pub(crate) fn handle(core: &Core, request: CoordinatorRequest, by: &DecidedBy) -> Result<Response> {
    match request {
        CoordinatorRequest::History { project } => {
            known(core, &project)?;
            let orchestration = core.orchestration_state();
            let state = orchestration.lock();
            let log = state.coordinator.get(&project);
            Ok(Response::Coordinator(CoordinatorResponse::History(
                Thread {
                    entries: log.map(|l| l.entries.clone()).unwrap_or_default(),
                    unread: log.map_or(0, Log::unread),
                    answering: log.map(|l| l.answering.clone()).unwrap_or_default(),
                    decides: decides(core, &project),
                    read_at_ms: log.map_or(0, |l| l.read_at_ms),
                },
            )))
        }
        CoordinatorRequest::Stop { project } => {
            known(core, &project)?;
            core.orchestration_state().answers.stop(&project);
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::Read { project } => {
            known(core, &project)?;
            let orchestration = core.orchestration_state();
            let mut state = orchestration.lock();
            if let Some(log) = state.coordinator.get_mut(&project)
                && log.read < log.made
            {
                log.read = log.made;
                log.read_at_ms = now_ms();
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
            known(core, &project)?;
            crate::agents::check_text(&text)?;
            let phone = matches!(by, DecidedBy::Phone { .. });
            // From a phone: the project's level below Bypass, or the lower
            // level the phone asks for, never a higher one; and the
            // project's account (which one is billed is chosen at the
            // computer).
            // Over several projects the level is capped in each project
            // an ask is handed to (`handed`).
            let access = if phone && !super::over::is_over(&project) {
                phone_access(core, &project, by).map(|cap| crate::companion::lower(cap, access))
            } else {
                access
            };
            let account = if phone { None } else { account };
            if !phone {
                remember_account(core, &project, account.clone());
            }
            let said = Said::You {
                text: text.clone(),
                context: context.clone(),
                edited: false,
            };
            // The person's `!` commands that wait go with it, as Ovra's
            // note after their words; the line shows their words only.
            let text = with_reacted(core, &project, text);
            let text = with_commands(core, &project, text);
            // Before the line shows: a Stop pressed at its Thinking counts.
            let stops = super::answer::stops_of(core, &project);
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
                handed: false,
                words: None,
                task_words: None,
            };
            keep_waiting(core, &message);
            let core = core.downgrade();
            tokio::spawn(async move { super::answer::reply(&core, message, stops).await });
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::StartOver { project } => {
            known(core, &project)?;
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
            // Starting over forgets: the next answer starts a conversation,
            // and one being written now is not kept.
            reset_kept(core, &project);
            let notes = newest_first(notes(core, &project));
            core.emit(CoordinatorEvent::Notes { project, notes });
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
        // Async, in `super::coordinator_requests`.
        CoordinatorRequest::ApplySettings { .. } => Err(crate::protocol::ProtocolError::new(
            ErrorCode::Internal,
            "handled elsewhere",
        )),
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
        CoordinatorRequest::Notes { project } => {
            known(core, &project)?;
            Ok(Response::Coordinator(CoordinatorResponse::Notes {
                notes: newest_first(notes(core, &project)),
            }))
        }
        CoordinatorRequest::NoteEdit { project, id, text } => {
            known(core, &project)?;
            crate::agents::check_text(&text)?;
            let text = text.trim();
            change_notes(core, &project, |notes, _| {
                let note = notes.iter_mut().find(|n| n.id == id)?;
                note.text = cut_note(text);
                Some(())
            })
            .ok_or_else(|| super::not_found("the note"))?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::Forget { project, id } => {
            known(core, &project)?;
            change_notes(core, &project, |notes, _| {
                let at = notes.iter().position(|n| n.id == id)?;
                notes.remove(at);
                Some(())
            });
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::Unforget { project, note } => {
            known(core, &project)?;
            crate::agents::check_text(&note.text)?;
            change_notes(core, &project, |notes, made| {
                // Only a note this project had: its id was made here.
                if note.id == 0 || note.id > made || notes.iter().any(|n| n.id == note.id) {
                    return None;
                }
                let at = notes.partition_point(|n| n.id < note.id);
                notes.insert(
                    at,
                    Note {
                        text: cut_note(&note.text),
                        subject: note.subject.as_deref().and_then(cut_subject),
                        ..note
                    },
                );
                Some(())
            });
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::React {
            project,
            id,
            emoji,
            on,
        } => {
            known(core, &project)?;
            crate::agents::reactions::check_emoji(&emoji)?;
            react(core, &project, id, &emoji, on, by)?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        CoordinatorRequest::Edit { project, id, text } => {
            known(core, &project)?;
            crate::agents::check_text(&text)?;
            edit(core, &project, id, &text, by)?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        // Read and written by `super::coordinator`, which knows the plan,
        // and by `super::later`.
        CoordinatorRequest::Plan { .. }
        | CoordinatorRequest::SetPlan { .. }
        | CoordinatorRequest::Later { .. }
        | CoordinatorRequest::LaterAdd { .. }
        | CoordinatorRequest::LaterEdit { .. }
        | CoordinatorRequest::LaterDrop { .. }
        | CoordinatorRequest::LaterUndrop { .. }
        | CoordinatorRequest::LaterMove { .. }
        | CoordinatorRequest::LaterStart { .. } => Err(crate::protocol::ProtocolError::new(
            ErrorCode::Internal,
            "the plan is answered elsewhere",
        )),
        CoordinatorRequest::UndoStartOver { project, id } => {
            known(core, &project)?;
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
            log.resets += 1;
            let (unread, answering) = (log.unread(), log.answering.clone());
            let notes = newest_first(log.notes());
            orchestration.save(&state);
            drop(state);
            core.emit(CoordinatorEvent::Message {
                project: project.clone(),
                entry: None,
                removed: Some(id),
                unread,
                answering,
            });
            // The notes from before the start over come back with it.
            core.emit(CoordinatorEvent::Notes { project, notes });
            Ok(Response::Ok(OkResponse::Ok))
        }
    }
}

/// Notes about reactions that wait for one project's next message, at most.
const REACTED_WAITING: usize = 8;

/// The longest part of an answer a yes by reaction quotes, in characters.
const REACTED_QUOTE: usize = 1_500;

/// `coordinator.react`: the person's reaction to the Coordinator's line
/// `id`. A yes on its latest answer, while it answers nothing else, is
/// answered at once (a [`Said::Reacted`] line); anything else waits for the
/// person's next message as Ovra's note.
fn react(
    core: &Core,
    project: &ProjectId,
    id: u64,
    emoji: &str,
    on: bool,
    by: &DecidedBy,
) -> Result<()> {
    use crate::agents::reactions::{is_yes, quoted};
    use crate::protocol::agents::{ReactedBy, Reaction};
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state
        .coordinator
        .get_mut(project)
        .ok_or_else(|| super::not_found(format!("line {id}")))?;
    let at = log
        .entries
        .iter()
        .position(|e| e.id == id)
        .ok_or_else(|| super::not_found(format!("line {id}")))?;
    let entry = &mut log.entries[at];
    if matches!(
        entry.said,
        Said::You { .. } | Said::Reacted { .. } | Said::Fresh
    ) {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::BadRequest,
            "only the Coordinator's lines take a reaction",
        ));
    }
    let mine = |r: &Reaction| r.by == ReactedBy::Person && r.emoji == emoji;
    if entry.reactions.iter().any(mine) == on {
        return Ok(());
    }
    if on {
        entry.reactions.push(Reaction {
            emoji: emoji.to_owned(),
            by: ReactedBy::Person,
        });
    } else {
        entry.reactions.retain(|r| !mine(r));
    }
    let changed = entry.clone();
    let answer = match &entry.said {
        Said::Reply { text, .. } => Some(text.clone()),
        _ => None,
    };
    let latest = !log.entries[at + 1..].iter().any(|e| {
        matches!(
            e.said,
            // A start over leaves the answer in an earlier conversation.
            Said::You { .. } | Said::Reacted { .. } | Said::Reply { .. } | Said::Fresh
        )
    });
    log.reacted
        .retain(|(line, e, _)| !(*line == id && e == emoji));
    let wake = match answer {
        Some(answer) if on && latest && is_yes(emoji) && log.answering.is_empty() => Some(answer),
        _ => {
            if on {
                if log.reacted.len() == REACTED_WAITING {
                    log.reacted.remove(0);
                }
                let what = match &changed.said {
                    Said::Reply { text, .. } => format!("your answer «{}»", quoted(text)),
                    said => {
                        let kind = serde_json::to_value(said)
                            .ok()
                            .and_then(|v| v["kind"].as_str().map(str::to_owned))
                            .unwrap_or_default();
                        format!("your earlier line ({kind}, line {id})")
                    }
                };
                let note = format!("The person reacted {emoji} to {what}.");
                log.reacted.push((id, emoji.to_owned(), note));
            }
            None
        }
    };
    // What the person asked that the answer they said yes to answers: a
    // task the yes starts runs those words, not Ovra's note about the yes.
    let asked = wake
        .as_ref()
        .and_then(|_| asked_line(&log.entries, changed.said.reply_to()));
    let (unread, answering) = (log.unread(), log.answering.clone());
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: Some(changed),
        removed: None,
        unread,
        answering,
    });
    let Some(answer) = wake else {
        return Ok(());
    };
    tracing::info!(project = %project.0, "the person said yes to the Coordinator by a reaction");
    // Before the line shows: a Stop pressed at its Thinking counts.
    let stops = super::answer::stops_of(core, project);
    let reply_to = say(
        core,
        project,
        Said::Reacted {
            to: id,
            emoji: emoji.to_owned(),
        },
    );
    let quote: String = answer.chars().take(REACTED_QUOTE).collect();
    let text = format!(
        "{emoji}\n\n<ovra-note>\nThe person reacted {emoji} to your latest answer, which means \
         yes: go on with what you recommended or proposed in it. Your answer was:\n{quote}\n\
         </ovra-note>"
    );
    let text = with_reacted(core, project, text);
    let phone = matches!(by, DecidedBy::Phone { .. });
    let message = super::answer::Message {
        project: project.clone(),
        reply_to,
        text,
        context: Vec::new(),
        agent: Default::default(),
        levels: Default::default(),
        access: phone_access(core, project, by),
        account: None,
        phone,
        handed: false,
        words: None,
        task_words: asked,
    };
    let core = core.downgrade();
    tokio::spawn(async move { super::answer::reply(&core, message, stops).await });
    Ok(())
}

/// The person's own line, with what they attached, that the line
/// `reply_to` answers: through a yes on an earlier answer and an edit too,
/// as such turns answer a [`Said::Reacted`] or [`Said::Edited`] line.
pub(super) fn asked_line(
    entries: &[crate::protocol::coordinator::Entry],
    reply_to: Option<u64>,
) -> Option<(String, Vec<ContextItem>)> {
    let mut id = reply_to?;
    // A chain of yeses is short; the bound only keeps a bad log from looping.
    for _ in 0..16 {
        let entry = entries.iter().find(|e| e.id == id)?;
        id = match &entry.said {
            Said::You { text, context, .. } => return Some((text.clone(), context.clone())),
            Said::Edited { to } => *to,
            Said::Reacted { to, .. } => entries.iter().find(|e| e.id == *to)?.said.reply_to()?,
            _ => return None,
        };
    }
    None
}

/// Keeps `message` until its line is answered, for [`send_again`].
fn keep_waiting(core: &Core, message: &super::answer::Message) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let Some(log) = state.coordinator.get_mut(&message.project) else {
        return;
    };
    let waiting = Waiting {
        message: message.clone(),
        again: false,
        sent: false,
    };
    log.waiting.insert(message.reply_to, waiting);
    orchestration.save(&state);
}

/// The Coordinator over several projects (`from`, called `name`) hands
/// `text` to `project`'s Coordinator (ADR 0038): a line of its own in the
/// project's conversation, answered as the person's line would be, at the
/// level the person chose (`None`: the project's) and the project's
/// account. From a phone it stays below Bypass. `said_by_person` is the
/// person's own line it was written from.
#[allow(clippy::too_many_arguments)]
pub(super) fn handed(
    core: &Core,
    project: &ProjectId,
    from: &ProjectId,
    name: &str,
    text: String,
    said_by_person: &str,
    access: Option<AccessLevel>,
    phone: bool,
) {
    let stops = super::answer::stops_of(core, project);
    let said = Said::Handed {
        from: from.clone(),
        name: name.to_owned(),
        text: text.clone(),
    };
    let reply_to = say(core, project, said);
    // The Coordinator reads whose words they are; a task gets the words.
    // A model wrote them: escaped, as any coordinator's text, but for what
    // the person wrote themselves (`Vec<String>` reaches the task as such).
    let text = crate::provenance::escaped_but_said(&text, said_by_person);
    let note = format!(
        "{text}\n\n<ovra-note>\nThe Coordinator of {} wrote this from the person's message to it.\n</ovra-note>",
        crate::provenance::escaped(name)
    );
    let message = super::answer::Message {
        project: project.clone(),
        reply_to,
        text: note,
        context: Vec::new(),
        agent: Default::default(),
        levels: Default::default(),
        access: if phone {
            Some(crate::companion::lower(phone_cap(core, project), access))
        } else {
            access
        },
        account: None,
        phone,
        handed: true,
        words: Some((text, Vec::new())),
        task_words: None,
    };
    keep_waiting(core, &message);
    let core = core.downgrade();
    tokio::spawn(async move { super::answer::reply(&core, message, stops).await });
}

/// The project, or the group or Home a conversation is over (ADR 0038),
/// is known.
pub(super) fn known(core: &Core, key: &ProjectId) -> Result<()> {
    if super::over::is_over(key) {
        return super::over::members(core, key)
            .map(|_| ())
            .ok_or_else(|| super::not_found("the group"));
    }
    core.project_store().get(key)?;
    Ok(())
}

/// Ovra's note on a line sent again after a restart.
const SENT_AGAIN: &str = "<ovra-note>\nOvra closed while you answered this message and has \
     started again. Part of it may be done already (files written, a task started): look before \
     you do it again.\n</ovra-note>";

/// Sends each of the person's lines that the last run quit before
/// answering to the Coordinator again, once, as they first sent it: work a
/// restart cut off goes on by itself (`docs/specs/stuck-and-resume.md`).
pub(super) fn send_again(core: &Core) {
    let lines: Vec<super::answer::Message> = {
        let orchestration = core.orchestration_state();
        let mut state = orchestration.lock();
        state
            .coordinator
            .values_mut()
            .flat_map(|log| log.waiting.values_mut())
            .filter(|w| w.again && !w.sent)
            .map(|w| {
                w.sent = true;
                w.message.clone()
            })
            .collect()
    };
    for mut message in lines {
        tracing::info!(project = %message.project.0, line = message.reply_to, "the Coordinator answers a line Ovra closed before answering");
        if !super::answer::too_short(&message.text, &message.context) {
            message.text = format!("{}\n\n{SENT_AGAIN}", message.text);
        }
        let stops = super::answer::stops_of(core, &message.project);
        let core = core.downgrade();
        tokio::spawn(async move { super::answer::reply(&core, message, stops).await });
    }
}

/// The note the Coordinator gets about the person's edit of their line that
/// said `old`.
fn edit_note(old: &str, new: &str) -> String {
    format!(
        "The person edited their message «{}». It now reads:\n<edited>\n{new}\n</edited>\n\
         Take the new words as what they meant. If your answer, or a task you started or \
         proposed for it, no longer fits them, say what changes and go on from there.",
        crate::agents::reactions::quoted(old)
    )
}

/// `coordinator.edit`: the person changes the words of their line `id`
/// (`docs/specs/edit-message.md`). The line takes the new words and says
/// "edited"; the Coordinator hears of it at once when it answers nothing
/// (a [`Said::Edited`] line it answers), else with the person's next
/// message, as reactions wait.
fn edit(core: &Core, project: &ProjectId, id: u64, text: &str, by: &DecidedBy) -> Result<()> {
    let new = text.trim_end();
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state
        .coordinator
        .get_mut(project)
        .ok_or_else(|| super::not_found(format!("line {id}")))?;
    // A line before the person last started over is no longer the
    // Coordinator's conversation.
    if log
        .entries
        .iter()
        .any(|e| e.id > id && matches!(e.said, Said::Fresh))
    {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::BadRequest,
            "that message is from an earlier conversation",
        ));
    }
    let entry = log
        .entries
        .iter_mut()
        .find(|e| e.id == id)
        .ok_or_else(|| super::not_found(format!("line {id}")))?;
    // What was attached is attached only at the computer: the phone may not
    // put new words to it (as `send` from the phone takes none).
    if matches!(by, DecidedBy::Phone { .. })
        && matches!(&entry.said, Said::You { context, .. } if !context.is_empty())
    {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::Forbidden,
            "a message with attachments is edited on the computer",
        ));
    }
    let Said::You {
        text: words,
        edited,
        context,
    } = &mut entry.said
    else {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::BadRequest,
            "only your own message can be edited",
        ));
    };
    if words.trim_end() == new {
        return Ok(());
    }
    let note = edit_note(words, new);
    new.clone_into(words);
    *edited = true;
    // A task started from the edited line runs with what was attached to it.
    let context = context.clone();
    let changed = entry.clone();
    let wake = log.answering.is_empty();
    if !wake {
        // The latest edit of a line has the last word.
        log.reacted
            .retain(|(line, emoji, _)| !(*line == id && emoji.is_empty()));
        if log.reacted.len() == REACTED_WAITING {
            log.reacted.remove(0);
        }
        log.reacted.push((id, String::new(), note.clone()));
    }
    let (unread, answering) = (log.unread(), log.answering.clone());
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: Some(changed),
        removed: None,
        unread,
        answering,
    });
    if !wake {
        return Ok(());
    }
    tracing::info!(project = %project.0, "the person edited a line for the Coordinator");
    let stops = super::answer::stops_of(core, project);
    let reply_to = say(core, project, Said::Edited { to: id });
    let text = with_reacted(core, project, format!("<ovra-note>\n{note}\n</ovra-note>"));
    let phone = matches!(by, DecidedBy::Phone { .. });
    let message = super::answer::Message {
        project: project.clone(),
        reply_to,
        text,
        context: Vec::new(),
        agent: Default::default(),
        levels: Default::default(),
        access: phone_access(core, project, by),
        account: None,
        phone,
        handed: false,
        words: Some((new.to_owned(), context)),
        task_words: None,
    };
    let core = core.downgrade();
    tokio::spawn(async move { super::answer::reply(&core, message, stops).await });
    Ok(())
}

/// `text` with the notes about the person's reactions that wait, which the
/// Coordinator reads after their words.
fn with_reacted(core: &Core, project: &ProjectId, text: String) -> String {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let Some(log) = state.coordinator.get_mut(project) else {
        return text;
    };
    if log.reacted.is_empty() {
        return text;
    }
    let notes: Vec<String> = std::mem::take(&mut log.reacted)
        .into_iter()
        .map(|(_, _, note)| note)
        .collect();
    orchestration.save(&state);
    format!("{text}\n\n<ovra-note>\n{}\n</ovra-note>", notes.join("\n"))
}

/// The Coordinator's reaction `emoji` to the person's line `id` (its
/// `REACT` label); a line that is gone or is not the person's takes none.
pub(super) fn agent_reacts(core: &Core, project: &ProjectId, id: u64, emoji: &str) {
    use crate::protocol::agents::{ReactedBy, Reaction};
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let Some(log) = state.coordinator.get_mut(project) else {
        return;
    };
    let Some(entry) = log
        .entries
        .iter_mut()
        .find(|e| e.id == id && matches!(e.said, Said::You { .. }))
    else {
        return;
    };
    let reaction = Reaction {
        emoji: emoji.to_owned(),
        by: ReactedBy::Agent,
    };
    if entry.reactions.contains(&reaction) {
        return;
    }
    entry.reactions.push(reaction);
    let changed = entry.clone();
    let (unread, answering) = (log.unread(), log.answering.clone());
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: Some(changed),
        removed: None,
        unread,
        answering,
    });
}

/// The level of a task a phone starts: the project's, never Bypass (ADR
/// 0032, item 19). `None` for a request from the computer.
pub(super) fn phone_access(
    core: &Core,
    project: &ProjectId,
    by: &DecidedBy,
) -> Option<AccessLevel> {
    if !matches!(by, DecidedBy::Phone { .. }) {
        return None;
    }
    Some(phone_cap(core, project))
}

/// The project's level as a phone may use it: below Bypass.
fn phone_cap(core: &Core, project: &ProjectId) -> AccessLevel {
    let level = core
        .project_store()
        .policy(project)
        .map(|p| crate::policy::access::level(&p))
        // In doubt, the level that asks.
        .unwrap_or(AccessLevel::AskFirst);
    crate::companion::capped(core, level)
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
    // What was not started now is kept for later (ADR 0039), in the
    // person's own words.
    let asked = entries.iter().find_map(|e| match &e.said {
        Said::You { text, .. } if e.id == reply_to => Some(text.clone()),
        _ => None,
    });
    if let Some(text) = asked {
        let title = text
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default();
        let note = (text.trim() != title.trim()).then_some(text.as_str());
        if let Err(error) = super::later::add(
            core,
            project,
            title,
            note,
            crate::protocol::coordinator::LaterFrom::You,
            Some(reply_to),
        ) {
            tracing::info!(error = %error, "not kept for later");
        }
    }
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
        Said::You { text, context, .. } if e.id == reply_to => {
            Some((text.clone(), context.clone()))
        }
        _ => None,
    });
    let Some((text, context)) = asked.filter(|_| proposed && !started_for(&entries, reply_to))
    else {
        return Err(crate::protocol::ProtocolError::new(
            ErrorCode::Conflict,
            "nothing waits to start for that line",
        ));
    };
    super::later::started_line(core, project, reply_to);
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
            // Assumption: a proposed task keeps no brief; it starts with
            // the person's message alone, as before.
            brief: None,
            earlier: super::answer::earlier_words(&core, &project, reply_to),
            about: None,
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

/// The Claude account the person's conversation with the Coordinator runs
/// with (the box's choice, `coordinator.send`), for the Coordinator's own
/// turns between messages: the project's default may be another account,
/// signed out. `None` for the project's.
pub(super) fn account(core: &Core, project: &ProjectId) -> Option<String> {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state
        .coordinator
        .get(project)
        .and_then(|l| l.account.clone())
}

/// Keeps the account of the person's message for [`account`].
fn remember_account(core: &Core, project: &ProjectId, account: Option<String>) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    if log.account != account {
        log.account = account;
        orchestration.save(&state);
    }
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

/// How often the person ended `project`'s kept conversation; an answer
/// reads it before its turn and hands it to [`keep_unless_reset`].
pub(super) fn resets(core: &Core, project: &ProjectId) -> u64 {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state.coordinator.get(project).map_or(0, |l| l.resets)
}

/// [`set_kept`], unless the person ended the conversation since `resets`
/// was read: then the conversation that read the old notes is not kept.
pub(super) fn keep_unless_reset(core: &Core, project: &ProjectId, resets: u64, kept: Option<Kept>) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    let kept = kept.filter(|_| log.resets == resets);
    if log.kept != kept {
        log.kept = kept;
        orchestration.save(&state);
    }
}

fn reset_kept(core: &Core, project: &ProjectId) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    log.resets += 1;
    if log.kept.take().is_some() {
        orchestration.save(&state);
    }
}

/// What `project`'s Coordinator remembers, oldest first (ADR 0034).
pub(super) fn notes(core: &Core, project: &ProjectId) -> Vec<Note> {
    let orchestration = core.orchestration_state();
    let state = orchestration.lock();
    state
        .coordinator
        .get(project)
        .map(Log::notes)
        .unwrap_or_default()
}

fn newest_first(mut notes: Vec<Note>) -> Vec<Note> {
    notes.reverse();
    notes
}

/// Changes `project`'s notes with `change`; when it says it changed them,
/// saves, tells the front ends, and forgets the kept conversation, which
/// read them as they were (ADR 0034).
fn change_notes(
    core: &Core,
    project: &ProjectId,
    change: impl FnOnce(&mut Vec<Note>, u64) -> Option<()>,
) -> Option<()> {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.get_mut(project)?;
    change(&mut log.notes, log.notes_made)?;
    log.kept = None;
    log.resets += 1;
    let notes = newest_first(log.notes());
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Notes {
        project: project.clone(),
        notes,
    });
    Some(())
}

/// Keeps a note the Coordinator wrote while answering the person's line
/// `from`, with a line in the conversation that says so (ADR 0034).
pub(super) fn remember(
    core: &Core,
    project: &ProjectId,
    kind: MemoryKind,
    subject: Option<&str>,
    text: &str,
    from: u64,
) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let log = state.coordinator.entry(project.clone()).or_default();
    let entry = log.remember(kind, subject, text, from, now_ms());
    let (unread, answering) = (log.unread(), log.answering.clone());
    let notes = newest_first(log.notes());
    orchestration.save(&state);
    drop(state);
    core.emit(CoordinatorEvent::Message {
        project: project.clone(),
        entry: Some(entry),
        removed: None,
        unread,
        answering,
    });
    core.emit(CoordinatorEvent::Notes {
        project: project.clone(),
        notes,
    });
}

/// The most characters of a note's subject.
const SUBJECT_CHARS: usize = 40;

/// A note's subject on one line, cut to [`SUBJECT_CHARS`]; `None` when
/// empty.
fn cut_subject(subject: &str) -> Option<String> {
    let one: String = subject.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.is_empty() {
        return None;
    }
    Some(one.chars().take(SUBJECT_CHARS).collect())
}

/// `text` cut to [`NOTE_CHARS`] characters, on one line.
fn cut_note(text: &str) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(NOTE_CHARS) {
        Some((at, _)) => format!("{}…", &one[..at]),
        None => one,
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
    let entry = add(log, said, now_ms());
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

/// Adds a line to the conversation and keeps track of the person's lines
/// that wait for an answer.
pub(super) fn add(log: &mut Log, said: Said, at_ms: u64) -> Entry {
    let answered = said.reply_to();
    let sent = matches!(
        said,
        Said::You { .. } | Said::Reacted { .. } | Said::Edited { .. }
    );
    let entry = log.add(said, at_ms);
    match answered {
        Some(answered) => log.answering.retain(|id| *id != answered),
        None if sent => log.answering.push(entry.id),
        None => {}
    }
    entry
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
        super::lead::check_in_later(core, &task);
    }
}

/// Forgets the conversations of projects that were removed; a store that
/// cannot answer now keeps them.
pub(super) fn retain(core: &Core, logs: &mut std::collections::BTreeMap<ProjectId, Log>) {
    logs.retain(|project, _| {
        if super::over::is_over(project) {
            return super::over::kept(core, project);
        }
        !matches!(core.project_store().get(project), Err(e) if e.code == ErrorCode::NotFound)
    });
}

/// `text` with the output of the person's finished `!` commands that wait
/// for their next message (`docs/specs/person-commands.md`), as a note from
/// Ovra the Coordinator reads after their words. The runs count as sent:
/// the person's line is written now, and the Coordinator reads it.
fn with_commands(core: &Core, project: &ProjectId, text: String) -> String {
    let at = crate::protocol::shell::RunsAt::Project {
        project: project.clone(),
    };
    let room = crate::agents::MAX_TEXT_BYTES.saturating_sub(text.len());
    let Some((note, ids)) = crate::shell::take(core, &at, room) else {
        return text;
    };
    crate::shell::settle(core, &at, &ids, true);
    format!("{text}\n\n<ovra-note>\n{note}\n</ovra-note>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_capped_cut_and_hidden_by_a_later_start_over() {
        let mut log = Log::default();
        let from = log.add(you("x"), 0).id;
        for n in 0..=NOTES {
            log.remember(MemoryKind::Fact, None, &format!("note {n}"), from, 0);
        }
        assert_eq!(log.notes.len(), NOTES);
        assert_eq!(log.notes[0].text, "note 1");
        let long = log.remember(MemoryKind::Preference, None, &"word\n ".repeat(80), from, 0);
        let Said::Remembered { text, .. } = &long.said else {
            panic!("{long:?}")
        };
        assert_eq!(text.chars().count(), NOTE_CHARS + 1);
        assert!(text.ends_with('…') && !text.contains('\n'));
        log.add(Said::Fresh, 0);
        assert!(log.notes().is_empty());
        let after = log.remember(MemoryKind::Decision, None, "after", from, 0);
        assert_eq!(log.notes().len(), 1);
        assert_eq!(log.notes()[0].line, after.id);
        // Once the start over leaves the kept lines, the notes before it go.
        for _ in 0..KEPT {
            log.add(you("y"), 0);
        }
        assert_eq!(log.notes.len(), 1);
    }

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
            edited: false,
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
                    edited: false,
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
