//! A project's Pace (`docs/specs/coordinator-setup.md` §4, ADR 0033): how
//! much its tasks spend. The core holds what it can enforce: how many parts
//! of one task work at once, the lead's and the parts' model, effort and
//! context, and the models of what runs beside them (Claude's own
//! subagents, its advisor). The rest is the lead's to do, from the note its
//! first message carries.

use std::sync::atomic::Ordering;

use crate::Core;
use crate::protocol::agents::{AgentModel, SessionMode};
use crate::protocol::levels::{AgentContext, AgentEffort, Cap, Level, LevelBy, LevelPick, rank};
use crate::protocol::projects::ProjectId;
use crate::protocol::team::Pace;
use crate::services::{Helpers, ToolRole};

const fn cap(model: AgentModel, effort: AgentEffort) -> Cap {
    Cap { model, effort }
}

/// What bounds a part's level at a pace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Bound {
    /// As the lead asks.
    None,
    /// At most this, and an early compact unless the lead asked a context.
    Ceiling(Cap),
    /// At least this.
    Floor(Cap),
}

/// One pace's levers (`docs/specs/coordinator-setup.md` §4): the lead's
/// level when no one chose one (`None` effort: the account's), the
/// parts' bound, and the model of Claude's own subagents.
#[derive(Debug, Clone, Copy)]
struct Levers {
    lead: (AgentModel, Option<AgentEffort>),
    parts: Bound,
    subagents: Option<AgentModel>,
}

fn levers(pace: Pace) -> Levers {
    use AgentEffort::{High, Medium};
    use AgentModel::{Fable, Haiku, Opus, Sonnet};
    match pace {
        Pace::Lite => Levers {
            lead: (Sonnet, Some(Medium)),
            parts: Bound::Ceiling(cap(Sonnet, Medium)),
            subagents: Some(Haiku),
        },
        Pace::Economy => Levers {
            lead: (Opus, Some(Medium)),
            parts: Bound::Ceiling(cap(Opus, Medium)),
            subagents: Some(Haiku),
        },
        Pace::Standard => Levers {
            lead: (Opus, None),
            parts: Bound::None,
            subagents: None,
        },
        Pace::Max => Levers {
            lead: (Opus, Some(High)),
            parts: Bound::Floor(cap(Opus, High)),
            subagents: None,
        },
        Pace::Ultra => Levers {
            lead: (Fable, Some(High)),
            parts: Bound::Floor(cap(Fable, High)),
            subagents: None,
        },
    }
}

/// `project`'s pace now; an unreadable setting is Standard. Ultra is Max
/// once a session found that the plan runs no Fable.
pub(crate) fn of(core: &Core, project: &ProjectId) -> Pace {
    let pace = core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.pace.get(project).copied())
        .unwrap_or_default();
    let no_fable = core
        .orchestration_state()
        .no_fable()
        .load(Ordering::Relaxed);
    if pace == Pace::Ultra && no_fable {
        Pace::Max
    } else {
        pace
    }
}

/// A session found that the plan runs no Fable: Ultra's tasks start on
/// Opus from now until Ovra starts again, when it tries Fable again.
pub(crate) fn fable_refused(core: &Core) {
    core.orchestration_state()
        .no_fable()
        .store(true, Ordering::Relaxed);
}

/// How many parts of one task may work at once: one in Lite, at most two
/// in Economy, otherwise as many as the project's limit (the Computer's,
/// or the person's number), and the task's own limit where that is more.
pub(super) fn parts_at_once(pace: Pace, task_limit: u32, project_limit: usize) -> u32 {
    match pace {
        Pace::Lite => task_limit.min(1),
        Pace::Economy => task_limit.min(2),
        Pace::Standard | Pace::Max | Pace::Ultra => {
            task_limit.max(u32::try_from(project_limit).unwrap_or(u32::MAX))
        }
    }
}

/// A task's places for parts: how many work at once, and whether a part
/// past them is refused (Lite and Economy hold the task to them) or waits
/// queued and starts when a place and the computer's memory and CPU allow.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Places {
    pub(crate) at_once: u32,
    pub(crate) held: bool,
}

/// [`Places`] for the task `entry` now. Takes the orchestration lock
/// ([`super::slots::limit`]): never call it under that lock.
pub(super) fn task_parts(core: &Core, entry: &super::tasks::Entry) -> Places {
    let pace = of(core, &entry.project);
    Places {
        at_once: parts_at_once(pace, entry.limits.max_workers, super::slots::limit(core)),
        held: matches!(pace, Pace::Lite | Pace::Economy),
    }
}

/// The lead's level: what the person, Settings or a template chose stays;
/// without a choice, the pace's model and effort, so its parts that it
/// asks nothing of follow.
pub(super) fn lead(
    pace: Pace,
    (level, pick): (Level, Option<LevelPick>),
) -> (Level, Option<LevelPick>) {
    if pick.is_some() || !level.is_default() {
        return (level, pick);
    }
    let (model, effort) = levers(pace).lead;
    (
        Level {
            model: Some(model),
            effort,
            context: level.context,
        }
        .fitted(),
        Some(LevelPick {
            by: LevelBy::Coordinator,
            why: Some(format!("The project's pace is {}", name(pace))),
        }),
    )
}

/// The pace's name as the setup page says it.
fn name(pace: Pace) -> &'static str {
    match pace {
        Pace::Lite => "Lite",
        Pace::Economy => "Economy",
        Pace::Standard => "Standard",
        Pace::Max => "Max",
        Pace::Ultra => "Ultra",
    }
}

/// A part's level as [`crate::protocol::levels::part_level`] gave it, with
/// the pace's bounds: in Lite and Economy a ceiling and an early compact
/// unless the lead asked for a context; in Max and Ultra a floor. A level
/// the person or Settings fixed stays theirs.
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
    let ceiling = match levers(pace).parts {
        Bound::None => return (level, pick),
        Bound::Floor(floor) => return (raised(level, floor), pick),
        Bound::Ceiling(ceiling) => ceiling,
    };
    let mut held = level.capped(ceiling);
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

/// `level` raised to `floor`: a lower or missing model or effort becomes
/// the floor's; a higher one stays.
fn raised(level: Level, floor: Cap) -> Level {
    let model = match level.model {
        Some(model) if rank(model) >= rank(floor.model) => model,
        _ => floor.model,
    };
    let effort = match level.effort {
        Some(effort) if effort >= floor.effort => effort,
        _ => floor.effort,
    };
    Level {
        model: Some(model),
        effort: Some(effort),
        context: level.context,
    }
    .fitted()
}

/// What runs beside a task's Claude session (`tools` is its role; none is
/// a session outside a task, which the pace leaves alone): in Lite and
/// Economy Claude's own subagents run on Haiku; in Standard a part below
/// Opus consults Opus as its advisor. Research sessions get nothing.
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
    let below_opus = level
        .model
        .is_some_and(|m| rank(m) < rank(AgentModel::Opus));
    Helpers {
        subagents: levers(pace).subagents,
        advisor: (part && pace == Pace::Standard && below_opus).then_some(AgentModel::Opus),
    }
}

/// Whether the check before Keep is skipped at `pace`.
pub(super) fn skips_check(pace: Pace) -> bool {
    matches!(pace, Pace::Lite | Pace::Economy)
}

/// The check before Keep when the project names no checker: Ovra's own,
/// read-only, with the check's own prompt alone, on the lead's model at
/// high effort in Max and Ultra; none at the other paces.
pub(super) fn checker(pace: Pace) -> Option<crate::team::parts::Part> {
    if !matches!(pace, Pace::Max | Pace::Ultra) {
        return None;
    }
    Some(crate::team::parts::Part {
        template: "Ovra's check".into(),
        agent: crate::protocol::agents::AgentKind::Claude,
        level: Some(Level {
            model: Some(levers(pace).lead.0),
            effort: Some(AgentEffort::High),
            context: AgentContext::Auto,
        }),
        access: None,
        note: String::new(),
        fell_back: None,
    })
}

/// Ovra's words for a lead's first message about the pace; none for
/// Standard.
pub(crate) fn note(pace: Pace) -> Option<&'static str> {
    match pace {
        Pace::Standard => None,
        Pace::Lite => Some(
            "Ovra: this project's pace is Lite. Do the task in one part where you can; one \
             part works at a time. Ovra holds parts at sonnet and medium effort, and they \
             compact early. Tell each part to run only the tests its change touches; the \
             full suite runs once, at the end.",
        ),
        Pace::Economy => Some(
            "Ovra: this project's pace is Economy. Split little and prefer one part; at most \
             two parts work at once. Ovra holds parts at opus and medium effort, and they \
             compact early. Tell each part to run only the tests its change touches; the \
             full suite runs once, at the end.",
        ),
        Pace::Max => Some(
            "Ovra: this project's pace is Max. Split the task into parallel parts where \
             their files do not overlap; Ovra holds every part at opus and high effort at \
             least. Tell each part to run the full test suite before it asks for review.",
        ),
        Pace::Ultra => Some(
            "Ovra: this project's pace is Ultra. Split the task into parallel parts where \
             their files do not overlap; Ovra holds every part at fable and high effort at \
             least. Tell each part to run the full test suite before it asks for review.",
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
        assert_eq!(parts_at_once(Pace::Lite, 3, 3), 1);
        assert_eq!(parts_at_once(Pace::Economy, 3, 3), 2);
        assert_eq!(parts_at_once(Pace::Economy, 1, 3), 1);
        assert_eq!(parts_at_once(Pace::Standard, 3, 6), 6);
        assert_eq!(parts_at_once(Pace::Standard, 3, 2), 3);
        assert_eq!(parts_at_once(Pace::Max, 3, 6), 6);
        assert_eq!(parts_at_once(Pace::Max, 5, 2), 5);
        assert_eq!(parts_at_once(Pace::Ultra, 3, 6), 6);
    }

    #[test]
    fn economy_holds_a_part_at_opus_medium_and_compacts_early() {
        let asked = (opus_high(), coordinator("Hard bug."));
        let (level, pick) = part(Pace::Economy, asked.clone(), None);
        assert_eq!(level.model, Some(AgentModel::Opus));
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
        assert_eq!(level.model, Some(AgentModel::Opus));
        assert_eq!(pick.map(|p| p.by), Some(LevelBy::Cap));
    }

    #[test]
    fn lite_holds_a_part_at_sonnet_medium() {
        let (level, pick) = part(Pace::Lite, (opus_high(), coordinator("Hard bug.")), None);
        assert_eq!(level.model, Some(AgentModel::Sonnet));
        assert_eq!(level.effort, Some(AgentEffort::Medium));
        assert_eq!(level.context, AgentContext::CompactEarly);
        assert_eq!(pick.map(|p| p.by), Some(LevelBy::Cap));
    }

    #[test]
    fn standard_and_a_fixed_level_are_left_alone() {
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
        assert_eq!(part(Pace::Ultra, person.clone(), None), person);
    }

    #[test]
    fn max_and_ultra_raise_a_part_to_their_floor() {
        let haiku = Level {
            model: Some(AgentModel::Haiku),
            effort: Some(AgentEffort::Low),
            context: AgentContext::Auto,
        };
        let (level, pick) = part(Pace::Max, (haiku, coordinator("Look-up.")), None);
        assert_eq!(level.model, Some(AgentModel::Opus));
        assert_eq!(level.effort, Some(AgentEffort::High));
        assert_eq!(pick.map(|p| p.by), Some(LevelBy::Coordinator));
        let xhigh = Level {
            effort: Some(AgentEffort::Xhigh),
            ..opus_high()
        };
        assert_eq!(part(Pace::Max, (xhigh, None), None).0, xhigh);
        assert_eq!(
            part(Pace::Max, (Level::default(), None), None).0.model,
            Some(AgentModel::Opus)
        );
        let (level, _) = part(Pace::Ultra, (opus_high(), None), None);
        assert_eq!(level.model, Some(AgentModel::Fable));
        assert_eq!(level.effort, Some(AgentEffort::High));
    }

    #[test]
    fn the_pace_sets_a_lead_no_one_chose_for() {
        let lead_of = |pace| {
            let (level, pick) = lead(pace, (Level::default(), None));
            assert_eq!(pick.as_ref().map(|p| p.by), Some(LevelBy::Coordinator));
            (level.model, level.effort)
        };
        use AgentEffort::{High, Medium};
        use AgentModel::{Fable, Opus, Sonnet};
        assert_eq!(lead_of(Pace::Lite), (Some(Sonnet), Some(Medium)));
        assert_eq!(lead_of(Pace::Economy), (Some(Opus), Some(Medium)));
        assert_eq!(lead_of(Pace::Standard), (Some(Opus), None));
        assert_eq!(lead_of(Pace::Max), (Some(Opus), Some(High)));
        assert_eq!(lead_of(Pace::Ultra), (Some(Fable), Some(High)));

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
        assert_eq!(lead(Pace::Ultra, template.clone()), template);
    }

    #[test]
    fn helpers_follow_the_pace() {
        let sonnet = Level {
            model: Some(AgentModel::Sonnet),
            ..Level::default()
        };
        for pace in [Pace::Lite, Pace::Economy] {
            let cheap = helpers_for(pace, true, sonnet);
            assert_eq!(cheap.subagents, Some(AgentModel::Haiku));
            assert_eq!(cheap.advisor, None);
        }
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
            helpers_for(Pace::Max, true, opus_high()),
            Helpers::default()
        );
        // A lead consults no advisor; its subagents follow the pace.
        assert_eq!(
            helpers_for(Pace::Standard, false, sonnet),
            Helpers::default()
        );
        assert_eq!(
            helpers_for(Pace::Economy, false, sonnet).subagents,
            Some(AgentModel::Haiku)
        );
    }

    #[test]
    fn the_check_before_keep_follows_the_pace() {
        assert!(skips_check(Pace::Lite) && skips_check(Pace::Economy));
        assert!(!skips_check(Pace::Standard));
        assert!(checker(Pace::Standard).is_none());
        let model = |pace| checker(pace).and_then(|p| p.level).and_then(|l| l.model);
        assert_eq!(model(Pace::Max), Some(AgentModel::Opus));
        assert_eq!(model(Pace::Ultra), Some(AgentModel::Fable));
    }

    #[test]
    fn only_standard_tells_the_lead_nothing() {
        assert_eq!(note(Pace::Standard), None);
        for (pace, word) in [
            (Pace::Lite, "Lite"),
            (Pace::Economy, "Economy"),
            (Pace::Max, "Max"),
            (Pace::Ultra, "fable"),
        ] {
            assert!(note(pace).is_some_and(|n| n.contains(word)), "{pace:?}");
        }
    }
}
