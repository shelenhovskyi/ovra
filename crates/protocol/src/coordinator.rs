//! `coordinator.*`: the person's conversation with the Coordinator, one per
//! project (`docs/specs/redesign-list.md`). What the person told it, the
//! Coordinator's own answers (`docs/specs/coordinator-answers.md`) and the
//! task each other message started; kept across restarts.

use serde::{Deserialize, Serialize};

use super::agents::{AgentKind, AgentModel, NotResumed, Reaction, SessionId};
use super::context::ContextItem;
use super::levels::TaskLevels;
use super::orchestration::TaskId;
use super::policy::AccessLevel;
use super::projects::ProjectId;
use super::review::ReviewState;

/// One line of the conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// 1, 2, ... in the order the project's lines were written.
    pub id: u64,
    /// When it was written, in ms since the Unix epoch.
    pub at_ms: u64,
    #[serde(flatten)]
    pub said: Said,
    /// The person's reactions to a Coordinator's line, and the
    /// Coordinator's to the person's (`docs/specs/reactions.md`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Reaction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Said {
    /// The person's message: the Coordinator answers it itself, or it is
    /// the prompt of the task it starts. `context`: what they attached with
    /// `@`, kept so a task started again from it gets it again.
    You {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        context: Vec<ContextItem>,
        /// The person changed its words since (`coordinator.edit`): `text`
        /// is the new words.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        edited: bool,
    },
    /// The Coordinator answered the person's line `reply_to` itself, in
    /// Markdown, after reading the project at most.
    Reply { reply_to: u64, text: String },
    /// The Coordinator started a task for the person's line `reply_to`.
    /// Its title is its session's name (`agents.rename` changes it).
    /// `again`: the stopped one-agent task, by its session, that this one
    /// starts again (the person asked to go on and its copy was gone); the
    /// list leaves that old row for Earlier tasks.
    Started {
        reply_to: u64,
        task: TaskId,
        session: SessionId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        again: Option<SessionId>,
    },
    /// The task for the person's line `reply_to` could not start, in words
    /// for people.
    NotStarted { reply_to: u64, message: String },
    /// Tasks the Coordinator started settled (`docs/specs/coordinator-lead.md`):
    /// what each came to, and the tasks still working then.
    Report {
        items: Vec<ReportItem>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        working: Vec<SessionId>,
        /// More settings held it back (daily reports, quiet hours): it
        /// counts as read, and the next [`Said::Digest`] names it.
        #[serde(default, skip_serializing_if = "is_false")]
        quiet: bool,
    },
    /// The person's line `reply_to` was passed on, unchanged, to
    /// `session` of the running task `task`: its lead or one of its parts.
    Forwarded {
        reply_to: u64,
        task: TaskId,
        session: SessionId,
    },
    /// The Coordinator of a group or of Home (`from`, called `name`)
    /// handed this project's Coordinator an ask (ADR 0038): answered as
    /// the person's line would be.
    Handed {
        from: ProjectId,
        name: String,
        text: String,
    },
    /// A group's or Home's Coordinator handed part of the person's line
    /// `reply_to` to the Coordinator of `project` (ADR 0038).
    HandedTo {
        reply_to: u64,
        project: ProjectId,
        text: String,
    },
    /// The person's line `reply_to` asked to go on with stopped or failed
    /// work: the sessions continued, each with its own access level, and
    /// those that could not, with why.
    Resumed {
        reply_to: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        sessions: Vec<SessionId>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        not_resumed: Vec<NotResumed>,
    },
    /// The person's line `reply_to` asked to stop tasks or agents (`STOP`),
    /// or to archive them (`ARCHIVE`): each stopped as their own Stop would,
    /// a task with all its agents. `sessions`: what it stopped, tasks by
    /// their leads; archived ones leave the person's list for Earlier tasks.
    Closed {
        reply_to: u64,
        sessions: Vec<SessionId>,
        #[serde(default, skip_serializing_if = "is_false")]
        archived: bool,
    },
    /// The person's line `reply_to` answered questions open on tasks'
    /// boards in words: the Coordinator sent each picked option as the
    /// person; `left`: what it could not send, with why.
    Answered {
        reply_to: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answers: Vec<QuestionAnswer>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        left: Vec<QuestionAnswer>,
    },
    /// A task asked the person a question that the project's rules settle:
    /// the Coordinator sent `answer` for them at once, relying on `rule`,
    /// copied from the rules files. The person may still change it in the
    /// task.
    Decided {
        task: TaskId,
        /// The session its task's page opens on.
        session: SessionId,
        /// The question, as an agent wrote it.
        question: String,
        answer: String,
        rule: String,
    },
    /// The person set the Coordinator to ask before it starts a task
    /// ([`Decides::Asks`]): the task for the person's line `reply_to`
    /// waits for their `coordinator.start`.
    Proposed { reply_to: u64 },
    /// The person started the conversation over (`coordinator.start_over`):
    /// the lines before this one stay, but the page shows them only when
    /// asked and the Coordinator no longer reads them.
    Fresh,
    /// The Coordinator wrote a note it keeps for later conversations
    /// (`REMEMBER`, ADR 0034): note `note` with its `text` as written then.
    Remembered { note: u64, text: String },
    /// A lesson proposed in answer to line `reply_to`, from the day lessons
    /// waited for the person's Keep (ADR 0037, since amended): kept only so
    /// such conversations still load; nothing writes it now and the page
    /// shows nothing for it.
    Lesson { reply_to: u64, text: String },
    /// The Coordinator changed the project's plan (`PLAN`, `DROP`, ADR
    /// 0034): what changed, in the person's words.
    Planned { text: String },
    /// A task the Coordinator started still works after `hours` (More
    /// settings, "Check in after"): it asks once whether to go on; the
    /// task goes on unless the person stops it.
    CheckIn {
        task: TaskId,
        session: SessionId,
        hours: u8,
    },
    /// The lead of a task the Coordinator started finished step `done` of
    /// `of` (More settings, "Reports: Each step"): `step` is its text, as
    /// the lead wrote it.
    Step {
        task: TaskId,
        session: SessionId,
        step: String,
        done: u8,
        of: u8,
    },
    /// The Coordinator proposed `changes` to its setup in answer to the
    /// person's line `reply_to` (`SET` lines); nothing changes until the
    /// person's `coordinator.apply_settings`.
    Settings {
        reply_to: u64,
        changes: Vec<super::team::Setting>,
    },
    /// The Coordinator over several projects (ADR 0038) drafted a skill
    /// for the person's own Claude (`SKILL` lines) in answer to line
    /// `reply_to`: `skills/<name>/SKILL.md` of the account `project`'s
    /// sessions run with, held to `request_settings_change`'s
    /// `personal_skill` rules. Nothing is written until the person's
    /// `coordinator.apply_settings` on this line, which only makes a new
    /// skill; [`Said::Applied`] then marks it saved.
    Skill {
        reply_to: u64,
        project: ProjectId,
        name: String,
        text: String,
    },
    /// The person's 👍 or ✅ on the Coordinator's latest answer `to`
    /// (`coordinator.react`): yes to what it recommends. The Coordinator
    /// answers it as the person's line; the page shows only the reaction.
    Reacted { to: u64, emoji: String },
    /// The person edited their line `to` (`coordinator.edit`) while the
    /// Coordinator answered nothing: it answers the edit as the person's
    /// line; the page shows only "edited" on the line.
    Edited { to: u64 },
    /// The person applied the proposal of line `settings`.
    Applied { settings: u64 },
    /// Once a day, or when quiet hours end: `settled` tasks were reported
    /// quietly since the last one, `waiting` of them need the person.
    Digest { settled: u32, waiting: u32 },
    /// Next steps the Coordinator offers after its reply to the person's
    /// line `reply_to` (`NEXT` lines): each a short message the person can
    /// send it with one press, as their own.
    Next { reply_to: u64, steps: Vec<String> },
    /// What the items of the `## Needs you` in the Coordinator's reply to
    /// the person's line `reply_to` are about, each with its press (owner,
    /// 2026-12-11: an item that only points elsewhere cannot be acted on).
    NeedsActs { reply_to: u64, acts: Vec<NeedsAct> },
}

/// One item of the Coordinator's `## Needs you` and the press it gets: it
/// opens the first of `sessions` (a task waiting for the person's look or
/// answer), or with `archive` archives them all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NeedsAct {
    /// The item, from 1, as the Needs you list numbers it.
    pub item: u32,
    pub sessions: Vec<SessionId>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub archive: bool,
}

/// A project's plan (ADR 0034, `docs/specs/plan-and-memory.md`): kept in
/// `.ovra/plan.md` while the person keeps one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    /// Whether the person keeps a plan in this project ("Keep a plan").
    pub on: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub goal: String,
    /// What done looks like, one line.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub done_means: String,
    /// In order: the stops on the way to the goal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stops: Vec<Stop>,
    /// Ideas not taken before any stop was set.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_taken: Vec<NotTaken>,
}

/// One stop of a [`Plan`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stop {
    pub title: String,
    pub state: StopState,
    /// Ideas not taken while this stop was the current one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_taken: Vec<NotTaken>,
    /// The tasks the Coordinator started for it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<PlanTask>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StopState {
    Done,
    /// Where the work is now; at most one.
    Now,
    Next,
}

/// An idea or a stop not taken, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotTaken {
    pub what: String,
    pub why: String,
}

/// Work kept for later in a project (`docs/specs/later.md`, ADR 0039).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LaterItem {
    /// 1, 2, ... in the order the project's items were made.
    pub id: u64,
    /// At most 120 characters.
    pub title: String,
    /// At most 2,000 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub from: LaterFrom,
    /// When it was made, in ms since the Unix epoch.
    pub at_ms: u64,
    /// The person's line it was kept from ("Not now" on a proposed task):
    /// starting that line's task takes it out of Later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u64>,
}

/// Who put a [`LaterItem`] in Later.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LaterFrom {
    /// The person: their words.
    You,
    /// The project's Coordinator: agent-written.
    Coordinator,
    /// The lead of `task` (`title` as the task was called then):
    /// agent-written.
    Task { task: TaskId, title: String },
}

/// A task of a [`Stop`], as the plan file names it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanTask {
    pub task: TaskId,
    pub title: String,
}

/// One line the Coordinator keeps for every later conversation of a
/// project (ADR 0034, `docs/specs/plan-and-memory.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// 1, 2, ... in the order the project's notes were written.
    pub id: u64,
    pub kind: MemoryKind,
    /// Agent-written or the person's own edit; at most 200 characters.
    pub text: String,
    /// When it was written, in ms since the Unix epoch.
    pub at_ms: u64,
    /// The conversation line that says it was remembered: notes from
    /// before the person started over are forgotten with the journal.
    pub line: u64,
    /// The person's line the Coordinator was answering when it wrote it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<u64>,
    /// What it is about, in a few words (`REMEMBER fact (deploys): ...`,
    /// ADR 0037): notes are grouped by it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subject: Option<String>,
}

/// What a [`Note`] is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemoryKind {
    /// How the person likes things done.
    Preference,
    /// Something the person decided.
    Decision,
    /// A fact about the project.
    Fact,
    /// What to do differently, from a task that failed or a result the
    /// person corrected; kept at once, the person discards it (ADR 0037).
    Lesson,
}

/// A question in a [`Said::Answered`]: the option sent, or why none was.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionAnswer {
    pub task: TaskId,
    /// The session its task's page opens on.
    pub session: SessionId,
    /// The question, as an agent wrote it.
    pub question: String,
    /// The option sent, or, in `left`, why nothing was.
    pub answer: String,
}

/// One settled task in a [`Said::Report`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReportItem {
    pub task: TaskId,
    /// The session its page opens on: its lead.
    pub session: SessionId,
    pub outcome: Outcome,
    /// The lead's last words, cut to three sentences, or the open question;
    /// written by an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// For a task whose work the person kept: the files that went into the
    /// project, in Ovra's own record (`decided`), whatever the lead said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// The person decided its changes themselves (Keep, Discard, a pull
    /// request), not Ovra: a report of only these is no news to them.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_you: bool,
    /// For a task that changed nothing (a question, a look-up): the lead's
    /// whole last message, Markdown, so the answer reads in the
    /// conversation; written by an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
}

/// What a settled task came to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Outcome {
    /// It ended its turn with nothing for the person to decide. `decided`:
    /// what the person already did with its changes, by its sessions'
    /// newest review items, as the task list words it (`approved`: Kept,
    /// `rejected`: Discarded, `published`: Ready for review); none when it
    /// changed nothing (No changes).
    Done {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        decided: Option<ReviewState>,
    },
    /// Its changes wait for Keep or Discard.
    Review,
    /// Its lead answered the person's words (an answer on a card, a line
    /// passed on) while its parts still work: `answer` is that reply.
    Replied,
    /// One of its sessions waits for an approval.
    Approval,
    /// A question to the person is open on its board.
    Question,
    /// Its lead failed; `retried` when Ovra had already resumed it once.
    Failed { message: String, retried: bool },
}

impl Said {
    /// The Coordinator's own lines, which count as unread.
    pub fn is_reply(&self) -> bool {
        !matches!(
            self,
            Self::You { .. }
                | Self::Reacted { .. }
                | Self::Edited { .. }
                | Self::Fresh
                | Self::NeedsActs { .. }
        )
    }

    /// A line the person has news in: a reply, but not a report of only
    /// what they decided themselves (ADHD-3), nor the receipt of what their
    /// own line asked for when all of it went through (a task started, a
    /// line passed on, work stopped or resumed, answers sent): the person
    /// caused it, so a "New" line over it on their return says nothing new.
    /// What went wrong in such a receipt (`not_resumed`, `left`) is news.
    pub fn is_news(&self) -> bool {
        match self {
            Self::Report { quiet: true, .. } => false,
            Self::Report { items, .. } => !items.iter().all(|i| i.by_you),
            Self::Started { .. }
            | Self::Forwarded { .. }
            | Self::HandedTo { .. }
            | Self::Closed { .. } => false,
            Self::Resumed { not_resumed, .. } => !not_resumed.is_empty(),
            Self::Answered { left, .. } => !left.is_empty(),
            // Said beside the reply that brings the news (the next steps
            // offered under it, too); the person's own.
            Self::Remembered { .. }
            | Self::Next { .. }
            | Self::Lesson { .. }
            | Self::Planned { .. }
            | Self::Settings { .. }
            | Self::Skill { .. }
            | Self::Applied { .. } => false,
            other => other.is_reply(),
        }
    }

    /// The person's line this one answers.
    pub fn reply_to(&self) -> Option<u64> {
        match self {
            Self::You { .. }
            | Self::Report { .. }
            | Self::Decided { .. }
            | Self::Fresh
            | Self::Remembered { .. }
            | Self::Planned { .. }
            | Self::CheckIn { .. }
            | Self::Step { .. }
            | Self::Applied { .. }
            | Self::Reacted { .. }
            | Self::Edited { .. }
            | Self::Handed { .. }
            | Self::Digest { .. } => None,
            Self::Reply { reply_to, .. }
            | Self::Started { reply_to, .. }
            | Self::NotStarted { reply_to, .. }
            | Self::Forwarded { reply_to, .. }
            | Self::HandedTo { reply_to, .. }
            | Self::Resumed { reply_to, .. }
            | Self::Closed { reply_to, .. }
            | Self::Answered { reply_to, .. }
            | Self::Settings { reply_to, .. }
            | Self::Skill { reply_to, .. }
            | Self::Next { reply_to, .. }
            | Self::NeedsActs { reply_to, .. }
            | Self::Lesson { reply_to, .. }
            | Self::Proposed { reply_to } => Some(*reply_to),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// Oldest first; the last 500.
    pub entries: Vec<Entry>,
    /// The Coordinator's lines written since the person last read it.
    pub unread: u32,
    /// The person's lines the Coordinator is working out an answer to now;
    /// not kept across restarts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub answering: Vec<u64>,
    /// How much the Coordinator decides alone in this project.
    #[serde(default)]
    pub decides: Decides,
    /// When the person last read the conversation, in ms since the Unix
    /// epoch; 0 before they ever did.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub read_at_ms: u64,
}

fn is_false(b: &bool) -> bool {
    !*b
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// How much a project's Coordinator decides alone (ADR 0028,
/// `docs/specs/coordinator-partner.md`). It never changes the access
/// level: a change of the goal, a step that cannot be undone, a loosening
/// of security and every approval stay the person's at each.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decides {
    /// It asks before it starts a task; the person answers the tasks'
    /// questions and keeps their work.
    Asks,
    /// As before ADR 0028: it starts tasks, the rules settle what they
    /// can, and Settings decide the rest.
    #[default]
    Balanced,
    /// It also takes a question's recommendation after 30 minutes and
    /// keeps finished work whose check passed.
    Alone,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum CoordinatorRequest {
    /// The conversation so far.
    #[serde(rename = "coordinator.history")]
    History { project: ProjectId },
    /// The person tells the Coordinator `text`. Answers `ok` once the
    /// person's line is written; the Coordinator then answers it itself
    /// (`reply`) or starts a task for it that splits into parts
    /// (`started`, `not_started`), with `agent`, `model` and `access` as
    /// `orchestration.start` takes them. A message that must run some
    /// other way (one agent in a copy, ...) goes with
    /// `orchestration.start` and `from_coordinator` instead.
    #[serde(rename = "coordinator.send")]
    Send {
        project: ProjectId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        context: Vec<ContextItem>,
        #[serde(default)]
        agent: AgentKind,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<AgentModel>,
        #[serde(default, skip_serializing_if = "TaskLevels::is_default")]
        levels: TaskLevels,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        access: Option<AccessLevel>,
        /// The Claude account the person sees in the box: the answer and
        /// the task run with it. `None` for the project's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account: Option<String>,
    },
    /// The person saw every line so far. Answers `ok`.
    #[serde(rename = "coordinator.read")]
    Read { project: ProjectId },
    /// The person stops the Coordinator's answer that is being written and
    /// the ones that wait for it: each of their lines goes without an
    /// answer, and a task already started goes on. Answers `ok`, also
    /// when nothing was being answered.
    #[serde(rename = "coordinator.stop")]
    Stop { project: ProjectId },
    /// The person starts the conversation over: a [`Said::Fresh`] line,
    /// unless the last line is one already. Nothing is deleted. Answers `ok`.
    #[serde(rename = "coordinator.start_over")]
    StartOver { project: ProjectId },
    /// Undo of `start_over`: the [`Said::Fresh`] line `id` goes, and the
    /// lines before it count again. Answers `ok`, also when it is gone.
    #[serde(rename = "coordinator.undo_start_over")]
    UndoStartOver { project: ProjectId, id: u64 },
    /// How much the Coordinator decides alone in `project`. Answers `ok`.
    #[serde(rename = "coordinator.set_decides")]
    SetDecides {
        project: ProjectId,
        decides: Decides,
    },
    /// Applies the changes the Coordinator proposed on line `id`
    /// ([`Said::Settings`]) as the setup page would, or saves the skill it
    /// drafted there ([`Said::Skill`]), once: a
    /// [`Said::Applied`] line. `time_zone`: the person's, for quiet hours.
    /// Answers `ok`.
    #[serde(rename = "coordinator.apply_settings")]
    ApplySettings {
        project: ProjectId,
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time_zone: Option<String>,
    },
    /// Starts the task the Coordinator proposed for the person's line
    /// `reply_to` ([`Said::Proposed`]). Answers `ok`; the conversation
    /// says `started` or `not_started`.
    #[serde(rename = "coordinator.start")]
    Start { project: ProjectId, reply_to: u64 },
    /// "Not now" on the task proposed for the person's line `reply_to`:
    /// a [`Said::NotStarted`] line, and it waits no more; `coordinator.start`
    /// still starts it. Answers `ok`.
    #[serde(rename = "coordinator.not_now")]
    NotNow { project: ProjectId, reply_to: u64 },
    /// What the Coordinator remembers: the notes since the person last
    /// started over, newest first.
    #[serde(rename = "coordinator.notes")]
    Notes { project: ProjectId },
    /// The person's own words for note `id`. Answers `ok`; the next
    /// message starts a new conversation that reads the notes as they are.
    #[serde(rename = "coordinator.note_edit")]
    NoteEdit {
        project: ProjectId,
        id: u64,
        text: String,
    },
    /// Forgets note `id`. Answers `ok`, also when it is gone; the next
    /// message starts a new conversation without it.
    #[serde(rename = "coordinator.forget")]
    Forget { project: ProjectId, id: u64 },
    /// Undo of `forget`: `note` comes back as it was. Answers `ok`.
    #[serde(rename = "coordinator.unforget")]
    Unforget { project: ProjectId, note: Note },
    /// The person reacts with `emoji` to line `id`, one the Coordinator
    /// wrote, or takes it back (`on` false). 👍 or ✅ on its latest answer
    /// also answers it: a [`Said::Reacted`] line. Answers `ok`, also when
    /// nothing changes.
    #[serde(rename = "coordinator.react")]
    React {
        project: ProjectId,
        id: u64,
        emoji: String,
        on: bool,
    },
    /// The person changes the words of their own line `id` to `text`
    /// (`docs/specs/edit-message.md`). The Coordinator hears of it: at
    /// once when it answers nothing (a [`Said::Edited`] line), else with
    /// the person's next message. The same words change nothing. Answers
    /// `ok`.
    #[serde(rename = "coordinator.edit")]
    Edit {
        project: ProjectId,
        id: u64,
        text: String,
    },
    /// The project's plan, read from `.ovra/plan.md`.
    #[serde(rename = "coordinator.plan")]
    Plan { project: ProjectId },
    /// "Keep a plan": on, the Coordinator keeps one in `.ovra/plan.md`;
    /// off, it no longer reads or changes it (the file stays). Answers `ok`.
    #[serde(rename = "coordinator.set_plan")]
    SetPlan { project: ProjectId, on: bool },
    /// What `project` keeps for later, in the person's order
    /// (`docs/specs/later.md`).
    #[serde(rename = "coordinator.later")]
    Later { project: ProjectId },
    /// The person keeps `title` (and `note`) for later, last. Answers `ok`.
    #[serde(rename = "coordinator.later_add")]
    LaterAdd {
        project: ProjectId,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// The person's own words for item `id`. Answers `ok`.
    #[serde(rename = "coordinator.later_edit")]
    LaterEdit {
        project: ProjectId,
        id: u64,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Drops item `id`. Answers `ok`, also when it is gone.
    #[serde(rename = "coordinator.later_drop")]
    LaterDrop { project: ProjectId, id: u64 },
    /// Undo of `later_drop`: item `id` comes back where it stood. Answers
    /// `ok`, also when the core no longer holds it.
    #[serde(rename = "coordinator.later_undrop")]
    LaterUndrop { project: ProjectId, id: u64 },
    /// Moves item `id` before item `before`, or last without it. Answers
    /// `ok`.
    #[serde(rename = "coordinator.later_move")]
    LaterMove {
        project: ProjectId,
        id: u64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<u64>,
    },
    /// Start on item `id`: its title becomes the person's line and a task
    /// starts for it; the item leaves Later. Answers `ok`.
    #[serde(rename = "coordinator.later_start")]
    LaterStart { project: ProjectId, id: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum CoordinatorResponse {
    #[serde(rename = "coordinator.history")]
    History(Thread),
    #[serde(rename = "coordinator.notes")]
    Notes { notes: Vec<Note> },
    #[serde(rename = "coordinator.plan")]
    Plan(Plan),
    #[serde(rename = "coordinator.later")]
    Later { items: Vec<LaterItem> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum CoordinatorEvent {
    /// A line was added, the line `removed` went (an undone start over),
    /// or (both absent) the person read the conversation elsewhere.
    #[serde(rename = "coordinator.message")]
    Message {
        project: ProjectId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entry: Option<Entry>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        removed: Option<u64>,
        unread: u32,
        /// As [`Thread::answering`].
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        answering: Vec<u64>,
    },
    /// The answer to the person's line `reply_to` so far, as it is
    /// written; the `coordinator.message` with the answer ends it. Not
    /// saved: a front end that missed it shows the answer when it comes.
    #[serde(rename = "coordinator.partial")]
    Partial {
        project: ProjectId,
        reply_to: u64,
        /// The answer so far, or with `at` the words that follow it.
        text: String,
        /// Where `text` goes, in UTF-16 code units of the answer so far:
        /// 0 means `text` is the whole of it; more means it follows the
        /// first `at` units the front end already has. A front end whose
        /// answer is not that long waits for the line.
        #[serde(default, skip_serializing_if = "is_zero")]
        at: u64,
        /// The tool call it runs now (an answer that reads, searches or
        /// runs commands before it writes), so the person sees it work.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        doing: Option<crate::agents::Activity>,
    },
    /// The project's notes changed: all of them, as `coordinator.notes`
    /// answers.
    #[serde(rename = "coordinator.notes")]
    Notes {
        project: ProjectId,
        notes: Vec<Note>,
    },
    /// The project's plan changed, or "Keep a plan" did.
    #[serde(rename = "coordinator.plan")]
    Plan { project: ProjectId, plan: Plan },
    /// What the project keeps for later changed: all of it, as
    /// `coordinator.later` answers.
    #[serde(rename = "coordinator.later")]
    Later {
        project: ProjectId,
        items: Vec<LaterItem>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let project = ProjectId("p1".into());
        let you = Entry {
            id: 1,
            at_ms: 1_000,
            reactions: Vec::new(),
            said: Said::You {
                text: "Add a dark theme".into(),
                context: Vec::new(),
                edited: false,
            },
        };
        let started = Entry {
            id: 2,
            at_ms: 1_200,
            reactions: Vec::new(),
            said: Said::Started {
                reply_to: 1,
                task: TaskId("t1".into()),
                session: SessionId("s1".into()),
                again: None,
            },
        };
        let reply = Entry {
            id: 4,
            at_ms: 1_400,
            reactions: Vec::new(),
            said: Said::Reply {
                reply_to: 1,
                text: "You are on `main`.".into(),
            },
        };
        let failed = Entry {
            id: 3,
            at_ms: 1_300,
            reactions: Vec::new(),
            said: Said::NotStarted {
                reply_to: 1,
                message: "Split among agents needs a git repository".into(),
            },
        };
        let report = Entry {
            id: 5,
            at_ms: 1_500,
            reactions: Vec::new(),
            said: Said::Report {
                items: vec![
                    ReportItem {
                        task: TaskId("t1".into()),
                        session: SessionId("s1".into()),
                        outcome: Outcome::Review,
                        text: Some("Added the theme switch.".into()),
                        kept: Vec::new(),
                        by_you: false,
                        answer: None,
                    },
                    ReportItem {
                        task: TaskId("t2".into()),
                        session: SessionId("s4".into()),
                        outcome: Outcome::Failed {
                            message: "API error".into(),
                            retried: true,
                        },
                        text: None,
                        kept: vec!["docs/adr/0140.md".into()],
                        by_you: true,
                        answer: None,
                    },
                ],
                working: vec![SessionId("s7".into())],
                quiet: false,
            },
        };
        let forwarded = Entry {
            id: 7,
            at_ms: 1_700,
            reactions: Vec::new(),
            said: Said::Forwarded {
                reply_to: 6,
                task: TaskId("t1".into()),
                session: SessionId("s1".into()),
            },
        };
        let resumed = Entry {
            id: 9,
            at_ms: 1_900,
            reactions: Vec::new(),
            said: Said::Resumed {
                reply_to: 8,
                sessions: vec![SessionId("s1".into()), SessionId("s2".into())],
                not_resumed: vec![NotResumed {
                    session: SessionId("s4".into()),
                    reason: "every agent place in this project is taken".into(),
                }],
            },
        };
        let answered = Entry {
            id: 11,
            at_ms: 2_100,
            reactions: Vec::new(),
            said: Said::Answered {
                reply_to: 8,
                answers: vec![QuestionAnswer {
                    task: TaskId("t1".into()),
                    session: SessionId("s1".into()),
                    question: "Keep the old flag?".into(),
                    answer: "Drop".into(),
                }],
                left: vec![QuestionAnswer {
                    task: TaskId("t2".into()),
                    session: SessionId("s4".into()),
                    question: "Delete the old data?".into(),
                    answer: "only you answer this one, in its task".into(),
                }],
            },
        };
        let decided = Entry {
            id: 12,
            at_ms: 2_200,
            reactions: Vec::new(),
            said: Said::Decided {
                task: TaskId("t1".into()),
                session: SessionId("s1".into()),
                question: "Add serde (MIT)?".into(),
                answer: "Yes".into(),
                rule: "Add permissive dependencies without asking.".into(),
            },
        };
        let proposed = Entry {
            id: 13,
            at_ms: 2_300,
            reactions: Vec::new(),
            said: Said::Proposed { reply_to: 8 },
        };
        let fresh = Entry {
            id: 10,
            at_ms: 2_000,
            reactions: Vec::new(),
            said: Said::Fresh,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Coordinator(CoordinatorRequest::History { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::Read { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::Stop { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::StartOver { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::UndoStartOver { project: project.clone(), id: 10 }),
                Request::Coordinator(CoordinatorRequest::SetDecides { project: project.clone(), decides: Decides::Asks }),
                Request::Coordinator(CoordinatorRequest::Start { project: project.clone(), reply_to: 8 }),
                Request::Coordinator(CoordinatorRequest::NotNow { project: project.clone(), reply_to: 8 }),
                Request::Coordinator(CoordinatorRequest::Send {
                    project: project.clone(),
                    text: "Which branch are we on?".into(),
                    context: Vec::new(),
                    agent: AgentKind::Claude,
                    model: None,
                    levels: Default::default(),
                    access: None,
                    account: None,
                }),
            ],
            "responses": [Response::Coordinator(CoordinatorResponse::History(Thread {
                entries: vec![you, started.clone(), failed, reply, report, forwarded, resumed, answered, decided, proposed, fresh],
                unread: 3,
                answering: vec![5],
                decides: Decides::Alone,
                read_at_ms: 0,
            }))],
            "events": [
                Event::from(CoordinatorEvent::Message {
                    project: project.clone(),
                    entry: Some(started),
                    removed: None,
                    unread: 1,
                    answering: vec![5],
                }),
                Event::from(CoordinatorEvent::Message {
                    project: project.clone(),
                    entry: None,
                    removed: Some(10),
                    unread: 0,
                    answering: Vec::new(),
                }),
                Event::from(CoordinatorEvent::Partial {
                    project: project.clone(),
                    reply_to: 5,
                    text: "You are on".into(),
                    at: 0,
                    doing: None,
                }),
                Event::from(CoordinatorEvent::Partial {
                    project,
                    reply_to: 5,
                    text: " main.".into(),
                    at: 10,
                    doing: None,
                }),
            ],
        }));
    }

    #[test]
    fn plan_wire_format_is_stable() {
        let project = ProjectId("p1".into());
        let plan = Plan {
            on: true,
            goal: "Ship the beta".into(),
            done_means: "Ten people use it".into(),
            stops: vec![Stop {
                title: "Login".into(),
                state: StopState::Now,
                not_taken: vec![NotTaken {
                    what: "OAuth".into(),
                    why: "email is enough".into(),
                }],
                tasks: vec![PlanTask {
                    task: TaskId("t3".into()),
                    title: "Add the login form".into(),
                }],
            }],
            not_taken: Vec::new(),
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Coordinator(CoordinatorRequest::Plan { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::SetPlan { project: project.clone(), on: true }),
            ],
            "responses": [
                Response::Coordinator(CoordinatorResponse::Plan(plan.clone())),
                Response::Coordinator(CoordinatorResponse::Plan(Plan::default())),
            ],
            "events": [Event::from(CoordinatorEvent::Plan { project, plan })],
            "line": Said::Planned { text: "Goal: Ship the beta".into() },
        }));
    }

    #[test]
    fn report_lines_wire_format_is_stable() {
        let quiet = Said::Report {
            items: vec![ReportItem {
                task: TaskId("t1".into()),
                session: SessionId("s1".into()),
                outcome: Outcome::Review,
                text: None,
                kept: Vec::new(),
                by_you: false,
                answer: None,
            }],
            working: Vec::new(),
            quiet: true,
        };
        let step = Said::Step {
            task: TaskId("t1".into()),
            session: SessionId("s1".into()),
            step: "Add the export button".into(),
            done: 2,
            of: 4,
        };
        let digest = Said::Digest {
            settled: 3,
            waiting: 1,
        };
        let settings = Said::Settings {
            reply_to: 4,
            changes: vec![
                super::super::team::Setting::Pace {
                    pace: super::super::team::Pace::Max,
                },
                super::super::team::Setting::Parts { template: None },
            ],
        };
        let applied = Said::Applied { settings: 5 };
        let apply = Request::Coordinator(CoordinatorRequest::ApplySettings {
            project: ProjectId("p1".into()),
            id: 5,
            time_zone: Some("Europe/Kyiv".into()),
        });
        let lesson = Said::Lesson {
            reply_to: 6,
            text: "Slides mean a deck, not notes".into(),
        };
        let skill = Said::Skill {
            reply_to: 7,
            project: ProjectId("p1".into()),
            name: "teamspace-api".into(),
            text: "---\nname: teamspace-api\ndescription: Tasks in Teamspace\n---\nUse the API.\n"
                .into(),
        };
        insta::assert_json_snapshot!(serde_json::json!([
            quiet, step, digest, settings, applied, apply, lesson, skill
        ]));
    }

    #[test]
    fn notes_wire_format_is_stable() {
        let project = ProjectId("p1".into());
        let note = Note {
            id: 3,
            kind: MemoryKind::Preference,
            text: "Pick designs from a page of variants".into(),
            at_ms: 2_000,
            line: 12,
            from: Some(11),
            subject: Some("design".into()),
        };
        let remembered = Entry {
            id: 12,
            at_ms: 2_000,
            reactions: Vec::new(),
            said: Said::Remembered {
                note: 3,
                text: note.text.clone(),
            },
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Coordinator(CoordinatorRequest::Notes { project: project.clone() }),
                Request::Coordinator(CoordinatorRequest::NoteEdit { project: project.clone(), id: 3, text: "Pick from variants".into() }),
                Request::Coordinator(CoordinatorRequest::Forget { project: project.clone(), id: 3 }),
                Request::Coordinator(CoordinatorRequest::Unforget { project: project.clone(), note: note.clone() }),
            ],
            "responses": [
                Response::Coordinator(CoordinatorResponse::Notes { notes: vec![note.clone()] }),
                Response::Coordinator(CoordinatorResponse::History(Thread {
                    entries: vec![remembered],
                    unread: 1,
                    answering: Vec::new(),
                    decides: Decides::Balanced,
                    read_at_ms: 1_500,
                })),
            ],
            "events": [Event::from(CoordinatorEvent::Notes { project, notes: vec![note] })],
        }));
        assert!(
            !Said::Remembered {
                note: 1,
                text: "x".into()
            }
            .is_news()
        );
    }

    #[test]
    fn a_report_of_only_what_the_person_decided_is_no_news() {
        let item = |by_you| ReportItem {
            task: TaskId("t1".into()),
            session: SessionId("s1".into()),
            outcome: Outcome::Done {
                decided: Some(crate::review::ReviewState::Approved),
            },
            text: None,
            kept: Vec::new(),
            by_you,
            answer: None,
        };
        let report = |items, quiet| Said::Report {
            items,
            working: Vec::new(),
            quiet,
        };
        assert!(!report(vec![item(true)], false).is_news());
        assert!(report(vec![item(true), item(false)], false).is_news());
        assert!(!report(vec![item(false)], true).is_news());
        assert!(
            Said::Digest {
                settled: 2,
                waiting: 1
            }
            .is_news()
        );
        assert!(!Said::Fresh.is_news());
    }

    /// The presses under a reply are no line of their own: never unread,
    /// and they say what they answer as `{"kind":"needs_acts",...}`.
    #[test]
    fn needs_acts_are_no_news_and_keep_their_wire_format() {
        let said = Said::NeedsActs {
            reply_to: 3,
            acts: vec![
                NeedsAct {
                    item: 1,
                    sessions: vec![SessionId("s1".into())],
                    archive: false,
                },
                NeedsAct {
                    item: 2,
                    sessions: vec![SessionId("s2".into()), SessionId("s3".into())],
                    archive: true,
                },
            ],
        };
        assert!(!said.is_reply() && !said.is_news());
        assert_eq!(said.reply_to(), Some(3));
        assert_eq!(
            serde_json::to_string(&said).unwrap_or_default(),
            r#"{"kind":"needs_acts","reply_to":3,"acts":[{"item":1,"sessions":["s1"]},{"item":2,"sessions":["s2","s3"],"archive":true}]}"#
        );
    }

    /// `ui/src/lib/protocol/coordinator-news.json`.
    #[derive(Deserialize)]
    struct NewsFile {
        cases: Vec<NewsCase>,
    }

    /// One case of the news file.
    #[derive(Deserialize)]
    struct NewsCase {
        said: Said,
        news: bool,
    }

    /// Which variant `said` is. No catch-all on purpose: a new line kind
    /// stops the build here, to be given a case in the news file.
    fn variant(said: &Said) -> usize {
        match said {
            Said::You { .. } => 0,
            Said::Reply { .. } => 1,
            Said::Started { .. } => 2,
            Said::NotStarted { .. } => 3,
            Said::Report { .. } => 4,
            Said::Forwarded { .. } => 5,
            Said::Handed { .. } => 6,
            Said::HandedTo { .. } => 7,
            Said::Resumed { .. } => 8,
            Said::Closed { .. } => 9,
            Said::Answered { .. } => 10,
            Said::Decided { .. } => 11,
            Said::Proposed { .. } => 12,
            Said::Fresh => 13,
            Said::Remembered { .. } => 14,
            Said::Lesson { .. } => 15,
            Said::Planned { .. } => 16,
            Said::CheckIn { .. } => 17,
            Said::Step { .. } => 18,
            Said::Settings { .. } => 19,
            Said::Skill { .. } => 20,
            Said::Reacted { .. } => 21,
            Said::Edited { .. } => 22,
            Said::Applied { .. } => 23,
            Said::Digest { .. } => 24,
            Said::Next { .. } => 25,
            Said::NeedsActs { .. } => 26,
        }
    }

    /// The UI draws "New" and counts the row's dot from the same file
    /// (`ui/src/lib/protocol/coordinator.ts`, `isNews`): every kind of line
    /// has a case, and each case says what `is_news` says.
    #[test]
    fn the_news_file_the_ui_reads_agrees_with_is_news_for_every_kind() {
        let file = include_str!("../../../ui/src/lib/protocol/coordinator-news.json");
        let cases =
            serde_json::from_str::<NewsFile>(file).map_or_else(|e| panic!("{e}"), |f| f.cases);
        let mut kinds = std::collections::BTreeSet::new();
        for case in &cases {
            kinds.insert(variant(&case.said));
            assert_eq!(case.said.is_news(), case.news, "{:?}", case.said);
        }
        assert_eq!(
            kinds.len(),
            27,
            "a kind of line has no case in the news file"
        );
    }

    #[test]
    fn next_steps_offered_under_a_reply_are_no_news() {
        let next = Said::Next {
            reply_to: 1,
            steps: vec!["Show the diff".into()],
        };
        assert!(next.is_reply());
        assert!(!next.is_news());
    }
}
