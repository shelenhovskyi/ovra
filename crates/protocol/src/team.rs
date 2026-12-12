//! `team.*`: how a project's Coordinator works (`docs/specs/coordinator-setup.md`,
//! ADR 0033): agent templates, who does what, pace and the computer's share.

use serde::{Deserialize, Serialize};

use super::agents::{AgentKind, AgentModel};
use super::coordinator::Decides;
use super::levels::AgentEffort;
use super::policy::AccessLevel;
use super::projects::ProjectId;

/// What an agent made from a template does in a task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Does {
    /// The task's lead: plans and splits it into parts.
    Plans,
    /// A part that changes files.
    #[default]
    Builds,
    /// Reads a ready part's work before Keep, as a second opinion.
    Checks,
    /// A part that only reads; starts no parts until a read-only part
    /// session exists (`docs/specs/coordinator-setup.md`).
    Researches,
}

/// Where a template is kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// `.ovra/agents/<name>.md` in the project, loaded only when trusted.
    Project,
    /// With the person's settings, for every project.
    #[default]
    Personal,
}

/// Who does one kind of work, and how.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Template {
    /// `^[a-z0-9][a-z0-9-]{0,39}$`; the file's name in a project.
    pub name: String,
    #[serde(default)]
    pub agent: AgentKind,
    /// Claude only; `None` lets the lead choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<AgentModel>,
    /// Claude only; `None` lets the lead choose.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<AgentEffort>,
    #[serde(default)]
    pub does: Does,
    /// At most this level; `None` is the task's. Never above the task's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<AccessLevel>,
    /// When the lead picks it, one sentence of at most 200 characters.
    #[serde(default)]
    pub when: String,
    /// Given to the agent after its role, at most 20 000 characters.
    #[serde(default)]
    pub instructions: String,
    /// Skill names from the project's catalog.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Another template's name, or `claude`, used when the agent is not
    /// ready; `None` is `claude`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<String>,
}

/// A template as `team.get` lists it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub place: Place,
    pub template: Template,
    /// Why it is not used (a file that cannot be read, an agent not
    /// installed, a project not trusted); `None` when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
}

/// An exception to the parts' default template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exception {
    /// Short words for the kind of part, e.g. "UI work"; at most 80 characters.
    pub when: String,
    pub template: String,
}

/// Who does what in one project's tasks; empty is today's behaviour:
/// Claude plans and does every part, nothing checks before Keep.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Steps {
    /// The lead's template (`does: plans`, Claude only for now).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plans: Option<String>,
    /// The parts' default template (`builds` or `researches`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parts: Option<String>,
    /// At most 8.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exceptions: Vec<Exception>,
    /// The checker's template (`does: checks`); `None` is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checks: Option<String>,
}

/// How much a project's Coordinator spends.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pace {
    /// One part at a time, everything on Sonnet, no check.
    Lite,
    /// Few parts, Opus at medium effort at most, no check.
    Economy,
    /// On Opus, split as the task needs.
    #[default]
    Standard,
    /// Parts in parallel up to the computer's limit on Opus at high effort,
    /// a check before Keep.
    Max,
    /// Max on Fable, or on Opus where the plan has no Fable.
    Ultra,
}

/// How much of the computer Ovra's agents use, for every project.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Computer {
    /// 2 agents at once; waits early on memory and CPU.
    Light,
    /// 3 agents at once; today's thresholds.
    #[default]
    Balanced,
    /// 6 agents at once; waits late.
    Most,
}

/// One project's setup, as `team.get` answers it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub templates: Vec<Listed>,
    pub steps: Steps,
    pub pace: Pace,
    pub computer: Computer,
    /// The person's "Agents at once" when it is not the computer level's
    /// (shown as Custom); `None` follows the level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agents_at_once: Option<u32>,
    /// Parts may run in Claude's cloud (ADR 0035).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cloud: bool,
    /// More settings; left out when all are the default.
    #[serde(default, skip_serializing_if = "More::is_default")]
    pub more: More,
}

/// What the Coordinator does with a task's changes once they are kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AfterKeep {
    /// Today's behaviour: the changes wait in the project.
    #[default]
    Nothing,
    /// Commits what the Keep took in, with the summary's `Done:` line.
    Commit,
    /// Also pushes the kept work to the task's own branch on `origin`.
    Push,
    /// Also opens a pull request from the task's own branch.
    PullRequest,
}

/// Where a task's work lands (ADR 0045, `docs/specs/pr-first.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lands {
    /// A pull request where the project's forge can open one for a
    /// private repository, else Keep.
    Auto,
    /// Always a pull request; a Keep that cannot open one is refused
    /// with the reason.
    PullRequest,
    /// Keep into the project, as before.
    Keep,
}

/// When Ovra merges a task's pull request by itself (ADR 0045, the merge
/// agreement of `docs/specs/pr-first.md`); unset is `Ask`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeRule {
    /// Never: Merge waits for the person's press.
    Ask,
    /// Ready, green, mergeable and not risky.
    UnlessRisky,
    /// Ready, green and mergeable.
    WhenGreen,
}

/// The Coordinator's More settings for one project
/// (`docs/specs/coordinator-setup.md` section 6); the default is today's
/// behaviour.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct More {
    /// Percent of the plan's five-hour window left for the person: 10, 20
    /// or 30. No new part starts while the latest known use is above the
    /// rest. `None` is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave_for_me: Option<u8>,
    /// When Claude hit its plan's limit, a lead's new parts start on this
    /// template (`builds`, not Claude); `None` waits for the reset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_limit: Option<String>,
    /// Hours after which a running task gets one check-in line: 1, 2 or 4;
    /// `None` is off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_in_after: Option<u8>,
    /// What done means: lines the lead must meet, given in its role text
    /// and to the checker. At most 8 lines of at most 200 characters.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub done_means: Vec<String>,
    #[serde(skip_serializing_if = "is_default")]
    pub after_keep: AfterKeep,
    /// Where tasks land; `None` is Ovra's default for every project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lands: Option<Lands>,
    /// When Ovra merges a task's pull request; `None` is not agreed yet,
    /// which asks the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge: Option<MergeRule>,
    /// Agents' replies to comments on a task's pull request are posted on
    /// the server by themselves; off, each waits on the task for the
    /// person's Post.
    #[serde(default, skip_serializing_if = "is_default")]
    pub replies: bool,
    #[serde(skip_serializing_if = "is_default")]
    pub reports: Reports,
    /// Hours when what can wait waits: news of tasks and questions that
    /// are not `must_answer` count as read and do not reach the phone; one
    /// line when they end says what waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quiet: Option<QuietHours>,
    /// The person's time zone (IANA name), for the daily report and quiet
    /// hours; the UI sends its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_zone: Option<String>,
}

/// One change the Coordinator proposes in words (`SET` lines,
/// `docs/specs/coordinator-setup.md` section 7): the same change a control
/// of the setup page makes, applied only by the person's Apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "key", rename_all = "snake_case", deny_unknown_fields)]
pub enum Setting {
    Decides {
        decides: Decides,
    },
    Pace {
        pace: Pace,
    },
    Computer {
        computer: Computer,
    },
    /// Who does the parts: a template, `None` for Claude.
    Parts {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template: Option<String>,
    },
    /// Who checks before Keep: a template, `None` for no check.
    Checks {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template: Option<String>,
    },
    Reports {
        reports: Reports,
    },
    /// `None` turns quiet hours off.
    Quiet {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        quiet: Option<QuietHours>,
    },
    CheckIn {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        hours: Option<u8>,
    },
    LeaveForMe {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent: Option<u8>,
    },
    AfterKeep {
        after_keep: AfterKeep,
    },
    /// `None` goes back to Ovra's default.
    Lands {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lands: Option<Lands>,
    },
    Merge {
        merge: MergeRule,
    },
    /// `None` waits for the reset.
    AtLimit {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        template: Option<String>,
    },
}

/// When the Coordinator says how its tasks are going.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reports {
    /// Also a line each time a task's lead finishes a step.
    Steps,
    /// When a task settles, as before.
    #[default]
    Ends,
    /// Reports of finished work count as read; one line a day, at 09:00 or
    /// when quiet hours end, says what came. What needs the person comes
    /// at once.
    Daily,
}

/// Quiet hours, `HH:MM` each in [`More::time_zone`]; `to` before `from`
/// spans midnight.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietHours {
    pub from: String,
    pub to: String,
}

impl More {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum TeamRequest {
    #[serde(rename = "team.get")]
    Get { project: ProjectId },
    /// Writes `template` to `place`; in a project, `.ovra/agents/<name>.md`.
    /// Answers `ok`.
    #[serde(rename = "team.save_template")]
    SaveTemplate {
        project: ProjectId,
        place: Place,
        template: Template,
    },
    /// Answers `ok`, also when it is gone. A step that named it falls back
    /// to Claude.
    #[serde(rename = "team.remove_template")]
    RemoveTemplate {
        project: ProjectId,
        place: Place,
        name: String,
    },
    /// Answers `ok`.
    #[serde(rename = "team.set_steps")]
    SetSteps { project: ProjectId, steps: Steps },
    /// Answers `ok`.
    #[serde(rename = "team.set_pace")]
    SetPace { project: ProjectId, pace: Pace },
    /// Lets `project`'s parts run in Claude's cloud, or not (ADR 0035).
    /// Refused for a project whose `origin` is not on github.com. Answers
    /// `ok`.
    #[serde(rename = "team.set_cloud")]
    SetCloud { project: ProjectId, on: bool },
    /// Replaces `project`'s More settings. Answers `ok`.
    #[serde(rename = "team.set_more")]
    SetMore { project: ProjectId, more: More },
    /// For every project. Answers `ok`.
    #[serde(rename = "team.set_computer")]
    SetComputer { computer: Computer },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum TeamResponse {
    #[serde(rename = "team.setup")]
    Setup(Setup),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum TeamEvent {
    /// `project`'s setup changed; `None` when every project's did (the
    /// computer, a personal template).
    #[serde(rename = "team.changed")]
    Changed {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<ProjectId>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Request, Response};

    #[test]
    fn wire_format_is_stable() {
        let project = ProjectId("p1".into());
        let builder = Template {
            name: "builder".into(),
            agent: AgentKind::Codex,
            model: None,
            effort: None,
            does: Does::Builds,
            access: None,
            when: "Code changes with tests".into(),
            instructions: "Write a failing test first.".into(),
            skills: vec![],
            fallback: Some("claude".into()),
        };
        let planner = Template {
            name: "planner".into(),
            agent: AgentKind::Claude,
            model: Some(AgentModel::Opus),
            effort: Some(AgentEffort::High),
            does: Does::Plans,
            access: Some(AccessLevel::EditFiles),
            when: String::new(),
            instructions: String::new(),
            skills: vec!["review".into()],
            fallback: None,
        };
        let steps = Steps {
            plans: Some("planner".into()),
            parts: Some("builder".into()),
            exceptions: vec![Exception {
                when: "UI work".into(),
                template: "designer".into(),
            }],
            checks: None,
        };
        let more = More {
            leave_for_me: Some(20),
            at_limit: Some("builder".into()),
            check_in_after: Some(2),
            done_means: vec!["The tests pass".into()],
            after_keep: AfterKeep::Commit,
            reports: Reports::Daily,
            quiet: Some(QuietHours {
                from: "22:00".into(),
                to: "08:00".into(),
            }),
            time_zone: Some("Europe/Kyiv".into()),
            lands: Some(Lands::PullRequest),
            merge: Some(MergeRule::UnlessRisky),
            replies: true,
        };
        insta::assert_json_snapshot!(serde_json::json!({
            "requests": [
                Request::Team(TeamRequest::Get { project: project.clone() }),
                Request::Team(TeamRequest::SaveTemplate {
                    project: project.clone(),
                    place: Place::Project,
                    template: builder.clone(),
                }),
                Request::Team(TeamRequest::RemoveTemplate {
                    project: project.clone(),
                    place: Place::Personal,
                    name: "old".into(),
                }),
                Request::Team(TeamRequest::SetSteps { project: project.clone(), steps: steps.clone() }),
                Request::Team(TeamRequest::SetPace { project: project.clone(), pace: Pace::Max }),
                Request::Team(TeamRequest::SetCloud { project: project.clone(), on: true }),
                Request::Team(TeamRequest::SetMore { project: project.clone(), more: more.clone() }),
                Request::Team(TeamRequest::SetComputer { computer: Computer::Light }),
            ],
            "responses": [Response::Team(TeamResponse::Setup(Setup {
                templates: vec![
                    Listed { place: Place::Project, template: builder, problem: None },
                    Listed {
                        place: Place::Personal,
                        template: planner,
                        problem: Some("Gemini is not installed".into()),
                    },
                ],
                steps,
                pace: Pace::Economy,
                computer: Computer::Most,
                agents_at_once: Some(4),
                cloud: true,
                more,
            }))],
            "events": [
                Event::from(TeamEvent::Changed { project: Some(project) }),
                Event::from(TeamEvent::Changed { project: None }),
            ],
        }));
    }

    #[test]
    fn an_empty_setup_reads_from_nothing() {
        let steps: Steps = serde_json::from_str("{}").expect("reads");
        assert_eq!(steps, Steps::default());
        let template: Template = serde_json::from_str(r#"{"name":"a"}"#).expect("reads");
        assert_eq!(template.agent, AgentKind::Claude);
        assert_eq!(template.does, Does::Builds);
    }
}
