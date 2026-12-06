//! A project's Pace (`docs/specs/coordinator-setup.md` §4, ADR 0033): how
//! much its tasks spend. The core holds what it can enforce: how many parts
//! of one task work at once, the lead's and the parts' model, effort and
//! context, and the models of what runs beside them (Claude's own
//! subagents, its advisor). The rest is the lead's to do, from the note its
//! first message carries.

use crate::Core;
use crate::protocol::agents::{AgentModel, SessionMode};
use crate::protocol::levels::{AgentContext, AgentEffort, Cap, Level, LevelBy, LevelPick};
use crate::protocol::projects::ProjectId;
use crate::protocol::team::Pace;
use crate::services::{Helpers, ToolRole};

/// Economy's parts at once, per task.
const ECONOMY_PARTS: u32 = 2;
/// Economy's ceiling for a part's model and effort.
const ECONOMY_CAP: Cap = Cap {
    model: AgentModel::Sonnet,
    effort: AgentEffort::Medium,
};

/// Max's floor for a part: Sonnet and high effort at least.
const MAX_FLOOR: Cap = Cap {
    model: AgentModel::Sonnet,
    effort: AgentEffort::High,
};

/// The lead's level when no one chose one: Economy's ceiling, or Opus and
/// high effort in Max.
const ECONOMY_LEAD: Cap = ECONOMY_CAP;
const MAX_LEAD: Cap = Cap {
    model: AgentModel::Opus,
    effort: AgentEffort::High,
};

/// `project`'s pace now; an unreadable setting is Standard.
pub(crate) fn of(core: &Core, project: &ProjectId) -> Pace {
    core.project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.pace.get(project).copied())
        .unwrap_or_default()
}

/// How many parts of one task may work at once: the task's own limit,
/// at most two in Economy, up to the project's (the Computer's) in Max.
pub(super) fn parts_at_once(pace: Pace, task_limit: u32, project_limit: usize) -> u32 {
    match pace {
        Pace::Economy => task_limit.min(ECONOMY_PARTS),
        Pace::Standard => task_limit,
        Pace::Max => task_limit.max(u32::try_from(project_limit).unwrap_or(u32::MAX)),
    }
}

/// [`parts_at_once`] for the task `entry` now. Takes the orchestration
/// lock ([`super::slots::limit`]): never call it under that lock.
pub(super) fn task_parts(core: &Core, entry: &super::tasks::Entry) -> u32 {
    parts_at_once(
        of(core, &entry.project),
        entry.limits.max_workers,
        super::slots::limit(core),
    )
}

/// The lead's level: what the person, Settings or a template chose stays;
/// without a choice, Economy runs it on Sonnet at medium effort and Max on
/// Opus at high, so its parts that it asks nothing of follow.
pub(super) fn lead(
    pace: Pace,
    (level, pick): (Level, Option<LevelPick>),
) -> (Level, Option<LevelPick>) {
    if pick.is_some() || !level.is_default() {
        return (level, pick);
    }
    let (cap, why) = match pace {
        Pace::Standard => return (level, pick),
        Pace::Economy => (ECONOMY_LEAD, "The project's pace is Economy"),
        Pace::Max => (MAX_LEAD, "The project's pace is Max"),
    };
    (
        Level {
            model: Some(cap.model),
            effort: Some(cap.effort),
            context: level.context,
        },
        Some(LevelPick {
            by: LevelBy::Coordinator,
            why: Some(why.into()),
        }),
    )
}

/// A part's level as [`crate::protocol::levels::part_level`] gave it, with
/// the pace's bounds: in Economy Sonnet and medium effort at most, and an
/// early compact unless the lead asked for a context; in Max Sonnet and
/// high effort at least. A level the person or Settings fixed stays theirs.
pub(super) fn part(
    pace: Pace,
    (level, pick): (Level, Option<LevelPick>),
    asked_context: Option<AgentContext>,
) -> (Level, Option<LevelPick>) {
    let fixed = pick
        .as_ref()
        .is_some_and(|p| matches!(p.by, LevelBy::Person | LevelBy::Settings));
    if fixed {
        return (level, pick);
    }
    if pace == Pace::Max {
        return (raised(level), pick);
    }
    if pace != Pace::Economy {
        return (level, pick);
    }
    let mut held = level.capped(ECONOMY_CAP);
    if asked_context.is_none_or(|c| c.is_auto()) {
        held.context = AgentContext::CompactEarly;
    }
    // Only a lower model or effort is the ceiling's doing.
    let lowered = held.model != level.model || held.effort != level.effort;
    let pick = if lowered {
        Some(LevelPick {
            by: LevelBy::Cap,
            why: pick.and_then(|p| p.why),
        })
    } else {
        pick
    };
    (held, pick)
}

/// `level` raised to [`MAX_FLOOR`]: a lower or missing model or effort
/// becomes the floor's; a higher one stays.
fn raised(level: Level) -> Level {
    let model = match level.model {
        Some(AgentModel::Opus) => AgentModel::Opus,
        _ => MAX_FLOOR.model,
    };
    let effort = match level.effort {
        Some(effort) if effort >= MAX_FLOOR.effort => effort,
        _ => MAX_FLOOR.effort,
    };
    Level {
        model: Some(model),
        effort: Some(effort),
        context: level.context,
    }
}

/// What runs beside a task's Claude session (`tools` is its role; none is
/// a session outside a task, which the pace leaves alone): in Economy
/// Claude's own subagents run on Haiku; a part on Sonnet consults Opus as
/// its advisor in Standard, and every part does in Max. Research sessions
/// get nothing.
pub(crate) fn helpers(
    core: &Core,
    project: &ProjectId,
    mode: SessionMode,
    tools: Option<ToolRole>,
    level: Level,
) -> Helpers {
    if mode == SessionMode::Research || tools.is_none() {
        return Helpers::default();
    }
    helpers_for(of(core, project), tools == Some(ToolRole::Worker), level)
}

/// [`helpers`] for a task session at `pace`; `part` for a worker.
fn helpers_for(pace: Pace, part: bool, level: Level) -> Helpers {
    let advisor = match pace {
        _ if !part => None,
        Pace::Economy => None,
        Pace::Standard => (level.model == Some(AgentModel::Sonnet)).then_some(AgentModel::Opus),
        Pace::Max => Some(AgentModel::Opus),
    };
    Helpers {
        subagents: (pace == Pace::Economy).then_some(AgentModel::Haiku),
        advisor,
    }
}

/// Max's check before Keep when the project names no checker: Claude on
/// Opus at high effort, read-only, with the check's own prompt alone.
pub(super) fn checker() -> crate::team::parts::Part {
    crate::team::parts::Part {
        template: "Ovra's check".into(),
        agent: crate::protocol::agents::AgentKind::Claude,
        level: Some(Level {
            model: Some(MAX_LEAD.model),
            effort: Some(MAX_LEAD.effort),
            context: AgentContext::Auto,
        }),
        access: None,
        note: String::new(),
        fell_back: None,
    }
}

/// Ovra's words for a lead's first message about the pace; none for
/// Standard.
pub(super) fn note(pace: Pace) -> Option<&'static str> {
    match pace {
        Pace::Standard => None,
        Pace::Economy => Some(
            "Ovra: this project's pace is Economy. Split little and prefer one part; at most \
             two parts work at once. Ovra holds parts at Sonnet and medium effort, and they \
             compact early. Tell each part to run only the tests its change touches; the \
             full suite runs once, at the end.",
        ),
        Pace::Max => Some(
            "Ovra: this project's pace is Max. Split the task into parallel parts where \
             their files do not overlap, and give hard parts opus and high effort; Ovra \
             holds every part at sonnet and high effort at least. Tell each part to run \
             the full test suite before it asks for review.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opus_high() -> Level {
        Level {
            model: Some(AgentModel::Opus),
            effort: Some(AgentEffort::High),
            context: AgentContext::Auto,
        }
    }

    fn coordinator(why: &str) -> Option<LevelPick> {
        Some(LevelPick {
            by: LevelBy::Coordinator,
            why: Some(why.into()),
        })
    }

    #[test]
    fn parts_at_once_follow_the_pace() {
        assert_eq!(parts_at_once(Pace::Economy, 3, 3), 2);
        assert_eq!(parts_at_once(Pace::Economy, 1, 3), 1);
        assert_eq!(parts_at_once(Pace::Standard, 3, 6), 3);
        assert_eq!(parts_at_once(Pace::Max, 3, 6), 6);
        assert_eq!(parts_at_once(Pace::Max, 5, 2), 5);
    }

    #[test]
    fn economy_holds_a_part_at_sonnet_medium_and_compacts_early() {
        let asked = (opus_high(), coordinator("Hard bug."));
        let (level, pick) = part(Pace::Economy, asked.clone(), None);
        assert_eq!(level.model, Some(AgentModel::Sonnet));
        assert_eq!(level.effort, Some(AgentEffort::Medium));
        assert_eq!(level.context, AgentContext::CompactEarly);
        let pick = pick.expect("a pick");
        assert_eq!(pick.by, LevelBy::Cap);
        assert_eq!(pick.why.as_deref(), Some("Hard bug."));

        // What the lead asked below the ceiling stays the lead's.
        let haiku = Level {
            model: Some(AgentModel::Haiku),
            effort: Some(AgentEffort::Low),
            context: AgentContext::Long,
        };
        let (level, pick) = part(
            Pace::Economy,
            (haiku, coordinator("Look-up.")),
            Some(AgentContext::Long),
        );
        assert_eq!(level.model, Some(AgentModel::Haiku));
        assert_eq!(level.effort, Some(AgentEffort::Low));
        assert_eq!(pick.map(|p| p.by), Some(LevelBy::Coordinator));

        // A context the lead asked for stays.
        let sonnet_long = Level {
            model: Some(AgentModel::Sonnet),
            effort: Some(AgentEffort::Medium),
            context: AgentContext::Long,
        };
        let (level, _) = part(
            Pace::Economy,
            (sonnet_long, coordinator("Long logs.")),
            Some(AgentContext::Long),
        );
        assert_eq!(level.context, AgentContext::Long);

        // No level at all gets the ceiling, not the account's default.
        let (level, pick) = part(Pace::Economy, (Level::default(), None), None);
        assert_eq!(level.model, Some(AgentModel::Sonnet));
        assert_eq!(pick.map(|p| p.by), Some(LevelBy::Cap));
    }

    #[test]
    fn other_paces_and_a_fixed_level_are_left_alone() {
        let asked = (opus_high(), coordinator("Hard bug."));
        assert_eq!(part(Pace::Standard, asked.clone(), None), asked);
        assert_eq!(part(Pace::Max, asked.clone(), None), asked);
        let person = (
            opus_high(),
            Some(LevelPick {
                by: LevelBy::Person,
                why: None,
            }),
        );
        assert_eq!(part(Pace::Economy, person.clone(), None), person);
    }

    #[test]
    fn max_raises_a_part_to_sonnet_high() {
        let haiku = Level {
            model: Some(AgentModel::Haiku),
            effort: Some(AgentEffort::Low),
            context: AgentContext::Auto,
        };
        let (level, pick) = part(Pace::Max, (haiku, coordinator("Look-up.")), None);
        assert_eq!(level.model, Some(AgentModel::Sonnet));
        assert_eq!(level.effort, Some(AgentEffort::High));
        assert_eq!(pick.map(|p| p.by), Some(LevelBy::Coordinator));
        let xhigh = Level {
            effort: Some(AgentEffort::Xhigh),
            ..opus_high()
        };
        assert_eq!(part(Pace::Max, (xhigh, None), None).0, xhigh);
        assert_eq!(
            part(Pace::Max, (Level::default(), None), None).0.model,
            Some(AgentModel::Sonnet)
        );
    }

    #[test]
    fn the_pace_sets_a_lead_no_one_chose_for() {
        let (level, pick) = lead(Pace::Economy, (Level::default(), None));
        assert_eq!(level.model, Some(AgentModel::Sonnet));
        assert_eq!(level.effort, Some(AgentEffort::Medium));
        assert_eq!(pick.as_ref().map(|p| p.by), Some(LevelBy::Coordinator));
        let (level, _) = lead(Pace::Max, (Level::default(), None));
        assert_eq!(
            (level.model, level.effort),
            (Some(AgentModel::Opus), Some(AgentEffort::High))
        );
        assert_eq!(
            lead(Pace::Standard, (Level::default(), None)),
            (Level::default(), None)
        );

        // A choice stays: the person's, Settings', a template's or a cap's.
        let person = (
            opus_high(),
            Some(LevelPick {
                by: LevelBy::Person,
                why: None,
            }),
        );
        assert_eq!(lead(Pace::Economy, person.clone()), person);
        let template = (
            opus_high(),
            coordinator("From the project's template for plans"),
        );
        assert_eq!(lead(Pace::Economy, template.clone()), template);
    }

    #[test]
    fn helpers_follow_the_pace() {
        let sonnet = Level {
            model: Some(AgentModel::Sonnet),
            ..Level::default()
        };
        let economy = helpers_for(Pace::Economy, true, sonnet);
        assert_eq!(economy.subagents, Some(AgentModel::Haiku));
        assert_eq!(economy.advisor, None);
        let standard = helpers_for(Pace::Standard, true, sonnet);
        assert_eq!(
            standard,
            Helpers {
                subagents: None,
                advisor: Some(AgentModel::Opus)
            }
        );
        assert_eq!(helpers_for(Pace::Standard, true, opus_high()).advisor, None);
        assert_eq!(
            helpers_for(Pace::Max, true, opus_high()).advisor,
            Some(AgentModel::Opus)
        );
        // A lead consults no advisor; its subagents follow the pace.
        let lead = helpers_for(Pace::Economy, false, sonnet);
        assert_eq!(
            lead,
            Helpers {
                subagents: Some(AgentModel::Haiku),
                advisor: None
            }
        );
        assert_eq!(
            helpers_for(Pace::Max, false, opus_high()),
            Helpers::default()
        );
    }

    #[test]
    fn only_economy_and_max_tell_the_lead() {
        assert_eq!(note(Pace::Standard), None);
        assert!(note(Pace::Economy).is_some_and(|n| n.contains("Economy")));
        assert!(note(Pace::Max).is_some_and(|n| n.contains("parallel")));
    }
}
