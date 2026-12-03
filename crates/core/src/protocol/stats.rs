//! `stats.*`: the project's week in numbers and a look back over the last
//! two weeks (`docs/specs/week-overview.md`). Read from git and the
//! activity log; nothing here costs, counts tokens or starts an agent.

use serde::{Deserialize, Serialize};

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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum StatsResponse {
    #[serde(rename = "stats.week")]
    Week(Week),
    #[serde(rename = "stats.look_back")]
    LookBack(LookBack),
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
            ],
            "responses": [
                Response::Stats(StatsResponse::Week(week)),
                Response::Stats(StatsResponse::LookBack(look)),
            ],
        }));
    }
}
