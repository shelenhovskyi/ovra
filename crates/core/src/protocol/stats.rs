//! `stats.*`: the project's week in numbers and a look back over the last
//! two weeks (`docs/specs/week-overview.md`), and each task's numbers
//! (`docs/specs/task-numbers.md`). Read from git, the activity log and
//! the tasks; nothing here costs or starts an agent.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::orchestration::TaskId;
use super::policy::PolicyRule;
use super::projects::ProjectId;

/// The days of `stats.week`'s heatmap and streak.
pub const HEAT_DAYS: u32 = 84;
/// The files `stats.week` names under "Changed most".
pub const MOST_CHANGED: usize = 5;
/// The days `stats.look_back` reads.
pub const LOOK_BACK_DAYS: u32 = 14;
/// How often the person must have allowed a command by hand before
/// `stats.look_back` offers to always allow it.
pub const ALLOW_MIN: u32 = 3;
/// The most `allow` suggestions `stats.look_back` makes.
pub const MAX_ALLOW: usize = 3;
/// The most notes `stats.look_back` returns.
pub const MAX_NOTES: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum StatsRequest {
    /// The last `days` (7 or 30) of the project, and its heatmap.
    /// `offset_min`: the person's time zone, minutes east of UTC, for
    /// where a day starts; today's offset counts for every day, so days
    /// across a daylight saving change may be an hour off.
    #[serde(rename = "stats.week")]
    Week {
        project: ProjectId,
        days: u32,
        #[serde(default)]
        offset_min: i32,
    },
    /// What the last [`LOOK_BACK_DAYS`] suggest: rules to always allow and
    /// the person's own words for an agent to turn into AGENTS.md lines.
    #[serde(rename = "stats.look_back")]
    LookBack { project: ProjectId },
    /// Adds the rule `stats.look_back` offers for `command`, as "Always
    /// allow" on an approval would. Answers `ok`; `bad_request` when no
    /// rule is offered for it now.
    #[serde(rename = "stats.allow")]
    Allow { project: ProjectId, command: String },
    /// Each task's numbers, oldest first: of `project`, or of all projects.
    #[serde(rename = "stats.tasks")]
    Tasks {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum StatsResponse {
    #[serde(rename = "stats.week")]
    Week(Week),
    #[serde(rename = "stats.look_back")]
    LookBack(LookBack),
    #[serde(rename = "stats.tasks")]
    Tasks(Vec<TaskNumbers>),
}

/// What one task (a lead and its agents, or one agent in its own copy)
/// spent and how it went, kept after its sessions are forgotten
/// (`docs/specs/task-numbers.md`). Keep and Discard stay in the activity
/// log, by session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskNumbers {
    pub task: TaskId,
    pub project: ProjectId,
    pub title: String,
    /// One agent in its own copy, without a lead.
    pub solo: bool,
    /// The lead's model (the agent's, for `solo`), if one was picked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The lead and its agents, for the activity log's entries.
    pub sessions: Vec<SessionId>,
    /// From its first message to its latest, ms since the Unix epoch.
    pub started_ms: u64,
    pub last_ms: u64,
    /// How long its sessions' turns ran, summed.
    pub busy_ms: u64,
    /// The agents its lead started.
    pub agents: u32,
    pub turns: u32,
    pub tokens_in: u64,
    pub tokens_out: u64,
    /// Tokens Claude's subagents spent inside its sessions.
    pub helper_tokens: u64,
    pub cost_micro_usd: u64,
    /// Messages its lead sent its agents.
    pub handoffs_down: u32,
    /// Ovra's notes to the lead about its agents (a report, a stop).
    pub handoffs_up: u32,
    /// Turns its lead (or the person, without a lead) started an agent on
    /// after that agent's first turn: sent back for more.
    pub rework: u32,
    /// The person's own messages to any of its sessions, the first one too.
    pub person_messages: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Week {
    /// Commits of HEAD in the range that touch the project, merges left out.
    pub commits: u32,
    /// Files those commits changed.
    pub files: u32,
    /// Lines they added and removed, binary files left out.
    pub added: u64,
    pub removed: u64,
    /// Reviews whose last decision in the range kept or discarded them.
    pub kept: u32,
    pub discarded: u32,
    /// The files the most commits in the range touched, most first.
    pub most_changed: Vec<FileCount>,
    /// The days of the last [`HEAT_DAYS`] with commits or kept reviews,
    /// oldest first.
    pub days: Vec<DayCount>,
    /// Days in a row with work, ending today or yesterday.
    pub streak: u32,
    /// More commits were made than Ovra reads; the numbers are short.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    /// Git could not be read (no repository): only the task numbers count.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_git: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileCount {
    /// Relative to the project.
    pub path: String,
    pub commits: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DayCount {
    /// Days since 1970-01-01 in the person's time.
    pub day: i64,
    /// Commits plus kept reviews.
    pub count: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookBack {
    /// Commands to always allow, most allowed first.
    pub allow: Vec<AllowSuggestion>,
    /// What the person told agents, newest first.
    pub notes: Vec<LookNote>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowSuggestion {
    /// The newest command the rule covers, as the agent ran it.
    pub command: String,
    /// How often the person allowed commands the rule covers.
    pub times: u32,
    /// The rule `stats.allow` adds.
    pub rule: PolicyRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LookNote {
    pub kind: NoteKind,
    pub text: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteKind {
    /// The person's words with "Ask for changes".
    Changes,
    /// The person's words with "Deny and explain".
    Denied,
    /// A review the person discarded.
    Discarded,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::policy::PolicyAction;
    use crate::protocol::{Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let p = || ProjectId("p1".into());
        let week = Week {
            commits: 3,
            files: 4,
            added: 120,
            removed: 7,
            kept: 2,
            discarded: 1,
            most_changed: vec![FileCount {
                path: "src/a.rs".into(),
                commits: 2,
            }],
            days: vec![DayCount {
                day: 20_425,
                count: 3,
            }],
            streak: 1,
            truncated: false,
            no_git: false,
        };
        let look = LookBack {
            allow: vec![AllowSuggestion {
                command: "pnpm vitest run".into(),
                times: 4,
                rule: PolicyRule {
                    tool: "Bash".into(),
                    pattern: Some("pnpm vitest run".into()),
                    action: PolicyAction::Auto,
                    exact: true,
                    from_approval: true,
                    added_ms: None,
                },
            }],
            notes: vec![LookNote {
                kind: NoteKind::Changes,
                text: "Run just check first".into(),
            }],
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Stats(StatsRequest::Week { project: p(), days: 7, offset_min: 120 }),
                Request::Stats(StatsRequest::LookBack { project: p() }),
                Request::Stats(StatsRequest::Allow { project: p(), command: "pnpm vitest run".into() }),
                Request::Stats(StatsRequest::Tasks { project: None }),
            ],
            "responses": [
                Response::Stats(StatsResponse::Week(week)),
                Response::Stats(StatsResponse::LookBack(look)),
                Response::Stats(StatsResponse::Tasks(vec![TaskNumbers {
                    task: TaskId("t1".into()),
                    project: p(),
                    title: "Fix login".into(),
                    solo: false,
                    model: Some("opus".into()),
                    sessions: vec![SessionId("s1".into())],
                    started_ms: 1_000,
                    last_ms: 61_000,
                    busy_ms: 30_000,
                    agents: 2,
                    turns: 5,
                    tokens_in: 1_000,
                    tokens_out: 100,
                    helper_tokens: 50,
                    cost_micro_usd: 20_000,
                    handoffs_down: 2,
                    handoffs_up: 2,
                    rework: 1,
                    person_messages: 1,
                }])),
            ],
        }));
    }
}
