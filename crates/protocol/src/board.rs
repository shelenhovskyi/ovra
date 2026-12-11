//! `board.*`: a task's board, where its agents, Ovra and the person leave
//! claims, questions, answers and notes (`docs/specs/task-board.md`).

use serde::{Deserialize, Serialize};

use super::agents::{AgentModel, AgreedTool};
use super::levels::AgentEffort;
use super::netproxy::AllowedHost;
use super::orchestration::TaskId;
use super::policy::{AccessLevel, PolicyRule};
use super::projects::ProjectId;
use super::servers::ServerDef;

/// `b1`, `b2`, ... in the order entries were written, per task.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EntryId(pub String);

/// Who wrote an entry. The core sets it from the caller, never from text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Author {
    Person,
    Coordinator,
    Worker { name: String },
    Ovra,
}

/// Whom a question is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Recipient {
    Person,
    Coordinator,
    Worker { name: String },
}

/// Why Ovra answered a question for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Taken {
    /// Nobody answered in 30 minutes: Ovra took the recommended option.
    Waited,
    /// The project's rules settle it ([`super::coordinator::Said::Decided`]).
    Rule,
}

/// What an entry says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EntryBody {
    /// A worker takes these paths (relative, globs allowed).
    Claim {
        /// The worker the claim is for: its author, or the coordinator's
        /// worker.
        worker: String,
        paths: Vec<String>,
        note: String,
    },
    /// The worker gives these paths back.
    Release {
        worker: String,
        paths: Vec<String>,
    },
    Question {
        to: Recipient,
        text: String,
        /// Answers to pick from, so the person can answer with one tap.
        #[serde(flatten)]
        choices: Box<Choices>,
    },
    Answer {
        question: EntryId,
        text: String,
        /// Set only when Ovra answered in the person's place, and why: the
        /// one thing that tells such an answer from Ovra's other answers
        /// (one that closes a question the person answered in their words,
        /// the lead's withdrawn question, an answer passed on to the
        /// questions it covers), which the person decided or nobody needs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        taken: Option<Taken>,
    },
    Note {
        text: String,
    },
    /// Something Ovra saw: an overlap, a review asked for, a stop.
    Ovra {
        text: String,
    },
}

/// What separates the picked options in the person's answer to a question
/// that takes several.
pub const PICKED_SEPARATOR: &str = "; ";

/// A question's answers to pick from (2 to 4, each one short line), the
/// one the asker recommends and why, what each option leads to, what the
/// asker does meanwhile and what waits on the answer
/// (`docs/specs/deferred-questions.md`). All empty for a free-text question.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choices {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// An index into `options`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<usize>,
    /// The person may pick several of `options`: their answer lists the
    /// picked ones, separated by [`PICKED_SEPARATOR`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// One line per option, in the same order: what picking it leads to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub consequences: Vec<String>,
    /// What the asker works on while the question waits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meanwhile: Option<String>,
    /// What depends on the answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub waits_on: Option<String>,
    /// The choice changes the goal or cannot be undone: only the person
    /// answers it, never a rule.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub must_answer: bool,
    /// The request in one short line, for its card; the text holds the rest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// An action for the person (sign in, plug in a device): the label of
    /// the button they press once it is done. No options with it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    /// With `done`: what the person presses when they cannot do it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
    /// A settings request (`request_settings_change`,
    /// `docs/specs/settings-requests.md`): the changes the person's UI
    /// applies, as the person, on one press. Always `must_answer`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub settings: Vec<SettingsChange>,
    /// The `settings` are an agreement (`propose_agreement`,
    /// `docs/specs/agreements.md`): what the task may use without asking.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub agreement: bool,
    /// Questions of the task's agents, asked of the asker, that this one
    /// puts to the person: the person's answer reaches each of them too.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub covers: Vec<EntryId>,
    /// Why a question made from a lead's report asks: the report's words
    /// before its `## Needs you`, for a card shown away from that report
    /// (the Coordinator's conversation). Only Ovra sets it; agents never
    /// read it back, as it is their own words.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

/// One change an agent asks the person to make, by key: a closed list,
/// each the same change a Settings control makes. The asking task is the
/// one whose board holds the request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "snake_case", deny_unknown_fields)]
pub enum SettingsChange {
    /// The asking task's access level (`agents.set_access`).
    TaskAccess { level: AccessLevel },
    /// The project's level for new tasks; never Auto or Bypass.
    NewTasksAccess { level: AccessLevel },
    /// A rule added to the project's rules; its `from_approval` and
    /// `added_ms` are the core's.
    Rule { rule: Box<PolicyRule> },
    /// A site: for the asking task's browser alone, or with `commands` on
    /// the project's network list, which its commands need.
    Site {
        site: AllowedHost,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        commands: bool,
    },
    /// The asking task's model.
    Model { model: AgentModel },
    /// The asking task's effort.
    Effort { effort: AgentEffort },
    /// How many agents may work at once (`agents.set_limit`).
    AgentLimit { limit: u32 },
    /// A server added to the project's `.ovra/servers.json`, which only the
    /// person changes; never with `env`.
    Server { server: ServerDef },
    /// A skill saved in the person's own Claude account folder
    /// (`~/.claude/skills/<name>/SKILL.md`, `catalog.write_personal`), which
    /// every session of that account loads, in every project. Agents never
    /// write that folder: the person saves it on one press.
    PersonalSkill { name: String, text: String },
    /// A folder beyond the asking task's boundary (`agents.grant`), written
    /// with `write`. Only Ovra asks for one, when the sandbox refused a
    /// command a path there (`docs/specs/task-boundary.md`, "Crossing").
    Folder {
        path: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        write: bool,
    },
    /// One of Ovra's tools the asking task then uses without asking
    /// (`agents.agree`); only in an agreement.
    OvraTool { name: AgreedTool },
    /// Pushes to each part's own branch without asking (`agents.agree`);
    /// only in an agreement.
    PushBranch,
    /// One call Claude's auto mode stopped, run once (ADR 0032): the
    /// person's approval of that exact `action`, which Claude stopped for
    /// `reason`. Only Ovra asks for one; applying it changes no setting.
    /// `summary`: the agent's own one-line description of the call, when
    /// it gave one; the card's title, with `action` under Details.
    /// `text`: the words one of Ovra's tools carries and `action` leaves
    /// out (a part's task, a message to an agent), under Details too.
    /// `tool`: one of Ovra's tools the person may always allow in the
    /// project instead (an `auto` rule for it, ADR 0032, amendment
    /// 2026-12-11); empty for any other call.
    Once {
        action: String,
        reason: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        summary: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        text: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        tool: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoardEntry {
    pub id: EntryId,
    pub author: Author,
    pub body: EntryBody,
    /// When it was written, Unix time in milliseconds; missing on entries
    /// saved before entries had a time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum BoardRequest {
    /// The task's entries from index `since`, oldest first.
    #[serde(rename = "board.list")]
    List {
        task: TaskId,
        #[serde(default)]
        since: usize,
    },
    /// The person's note.
    #[serde(rename = "board.post")]
    Post { task: TaskId, text: String },
    /// The person's answer to a question.
    #[serde(rename = "board.answer")]
    Answer {
        task: TaskId,
        question: EntryId,
        text: String,
    },
    /// Whether Ovra takes the recommended answer of a question nobody
    /// answered in 30 minutes (`docs/specs/deferred-questions.md`).
    #[serde(rename = "board.take_recommended")]
    TakeRecommended,
    /// Turns that on or off; answers `board.take_recommended`.
    #[serde(rename = "board.set_take_recommended")]
    SetTakeRecommended { on: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BoardResponse {
    #[serde(rename = "board.entries")]
    Entries {
        entries: Vec<BoardEntry>,
        /// The index after the last entry: pass it as `since` next time.
        next: usize,
        /// Questions for the person that wait: nobody answered, skipped or
        /// withdrew them, and parts asking for the very same settings show
        /// as their first. The one list the window shows
        /// (`docs/specs/flow-state.md`, D).
        open_for_person: Vec<EntryId>,
    },
    #[serde(rename = "board.entry")]
    Entry(Box<BoardEntry>),
    #[serde(rename = "board.take_recommended")]
    TakeRecommended { on: bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BoardEvent {
    /// A new entry on a task's board.
    #[serde(rename = "board.changed")]
    Changed {
        project: ProjectId,
        task: TaskId,
        entry: BoardEntry,
        /// The questions for the person that wait after this entry, as in
        /// `board.entries`: the window shows these and works out none
        /// itself (`docs/specs/flow-state.md`, D).
        open_for_person: Vec<EntryId>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_read_as_the_ui_expects() {
        let entry = BoardEntry {
            id: EntryId("b2".into()),
            author: Author::Worker {
                name: "lint".into(),
            },
            body: EntryBody::Question {
                to: Recipient::Person,
                text: "Keep the old flag?".into(),
                choices: Box::default(),
            },
            at_ms: Some(1_700_000_000_000),
        };
        insta::assert_json_snapshot!(entry, @r#"
        {
          "id": "b2",
          "author": {
            "kind": "worker",
            "name": "lint"
          },
          "body": {
            "kind": "question",
            "to": {
              "kind": "person"
            },
            "text": "Keep the old flag?"
          },
          "at_ms": 1700000000000
        }
        "#);
        let old: Result<BoardEntry, _> = serde_json::from_str(
            r#"{"id":"b1","author":{"kind":"ovra"},"body":{"kind":"note","text":"x"}}"#,
        );
        assert!(matches!(old, Ok(BoardEntry { at_ms: None, .. })));
    }

    #[test]
    fn a_question_with_options_reads_as_the_ui_expects_and_old_ones_still_load() {
        let body = EntryBody::Question {
            to: Recipient::Person,
            text: "Keep the old flag?".into(),
            choices: Box::new(Choices {
                options: vec!["Keep".into(), "Drop".into()],
                recommended: Some(1),
                multiple: true,
                reason: Some("Nobody uses it".into()),
                consequences: vec!["Old configs keep working".into(), "Less to test".into()],
                meanwhile: Some("Writing docs".into()),
                waits_on: Some("The release".into()),
                must_answer: false,
                title: Some("Keep the old flag?".into()),
                done: None,
                fallback: None,
                settings: Vec::new(),
                agreement: false,
                covers: vec![EntryId("b2".into())],
                context: Some("Two flags read the same file.".into()),
            }),
        };
        insta::assert_json_snapshot!(body, @r#"
        {
          "kind": "question",
          "to": {
            "kind": "person"
          },
          "text": "Keep the old flag?",
          "options": [
            "Keep",
            "Drop"
          ],
          "recommended": 1,
          "multiple": true,
          "reason": "Nobody uses it",
          "consequences": [
            "Old configs keep working",
            "Less to test"
          ],
          "meanwhile": "Writing docs",
          "waits_on": "The release",
          "title": "Keep the old flag?",
          "covers": [
            "b2"
          ],
          "context": "Two flags read the same file."
        }
        "#);
        let old: Result<EntryBody, _> =
            serde_json::from_str(r#"{"kind":"question","to":{"kind":"person"},"text":"?"}"#);
        assert!(
            matches!(old, Ok(EntryBody::Question { choices, .. }) if *choices == Choices::default())
        );
    }
}
