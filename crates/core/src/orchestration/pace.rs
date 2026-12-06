//! A project's Pace (`docs/specs/coordinator-setup.md` §4, ADR 0033): how
//! much its tasks spend. The core holds what it can enforce: how many parts
//! of one task work at once and the parts' model, effort and context. The
//! rest is the lead's to do, from the note its first message carries.

use crate::Core;
use crate::protocol::agents::AgentModel;
use crate::protocol::levels::{AgentContext, AgentEffort, Cap, Level, LevelBy, LevelPick};
use crate::protocol::projects::ProjectId;
use crate::protocol::team::Pace;

/// Economy's parts at once, per task.
const ECONOMY_PARTS: u32 = 2;
/// Economy's ceiling for a part's model and effort.
const ECONOMY_CAP: Cap = Cap {
    model: AgentModel::Sonnet,
    effort: AgentEffort::Medium,
};

/// `project`'s pace now; an unreadable setting is Standard.
pub(super) fn of(core: &Core, project: &ProjectId) -> Pace {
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

/// A part's level as [`crate::protocol::levels::part_level`] gave it, with
/// Economy's ceiling: Sonnet and medium effort at most, and an early
/// compact unless the lead asked for a context. A level the person or
/// Settings fixed stays theirs.
pub(super) fn part(
    pace: Pace,
    (level, pick): (Level, Option<LevelPick>),
    asked_context: Option<AgentContext>,
) -> (Level, Option<LevelPick>) {
    let fixed = pick
        .as_ref()
        .is_some_and(|p| matches!(p.by, LevelBy::Person | LevelBy::Settings));
    if pace != Pace::Economy || fixed {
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

/// Ovra's words for a lead's first message about the pace; none for
/// Standard.
pub(super) fn note(pace: Pace) -> Option<&'static str> {
    match pace {
        Pace::Standard => None,
        Pace::Economy => Some(
            "Ovra: this project's pace is Economy. Split little and prefer one part; at most \
             two parts work at once. Ovra holds parts at Sonnet and medium effort, and they \
             compact early.",
        ),
        Pace::Max => Some(
            "Ovra: this project's pace is Max. Split the task into parallel parts where \
             their files do not overlap, and give hard parts opus and high effort.",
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
    fn only_economy_and_max_tell_the_lead() {
        assert_eq!(note(Pace::Standard), None);
        assert!(note(Pace::Economy).is_some_and(|n| n.contains("Economy")));
        assert!(note(Pace::Max).is_some_and(|n| n.contains("parallel")));
    }
}
