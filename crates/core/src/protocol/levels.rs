//! How hard a Claude session thinks: its model, effort and context, who
//! picked them and why (`docs/specs/model-effort.md`). The model itself is
//! [`AgentModel`].

use serde::{Deserialize, Serialize};

use super::agents::AgentModel;

/// `claude --effort`. Closed set: nothing else reaches the command line.
/// Ordered from least to most, for a ceiling.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentEffort {
    Low,
    Medium,
    High,
    Xhigh,
    Max,
}

impl AgentEffort {
    /// The word `claude --effort` takes.
    pub fn word(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Xhigh => "xhigh",
            Self::Max => "max",
        }
    }
}

/// How much conversation a session keeps before Claude compacts it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentContext {
    /// The model's own window.
    #[default]
    Auto,
    /// The model's long-context variant (`sonnet[1m]`, `opus[1m]`,
    /// `fable[1m]`); not Haiku.
    Long,
    /// Compacts at [`COMPACT_EARLY_TOKENS`]: a focused, cheaper session.
    CompactEarly,
}

impl AgentContext {
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }
}

/// The window of [`AgentContext::CompactEarly`], as `claude --autocompact`
/// takes it (100k at least).
pub const COMPACT_EARLY_TOKENS: u32 = 200_000;

/// The `--model` value for `model` with `context`: the long-context
/// variant when asked for and there is one.
pub fn model_arg(model: AgentModel, context: AgentContext) -> String {
    match (context, model) {
        (AgentContext::Long, AgentModel::Fable | AgentModel::Opus | AgentModel::Sonnet) => {
            format!("{}[1m]", model.alias())
        }
        _ => model.alias().to_owned(),
    }
}

/// A session's model, effort and context together.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Level {
    /// `None` runs the account's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<AgentModel>,
    /// `None` runs the account's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<AgentEffort>,
    #[serde(default, skip_serializing_if = "AgentContext::is_auto")]
    pub context: AgentContext,
}

impl Level {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `self` held under `cap`: a missing or higher model or effort becomes
    /// the cap's; a long context stays only on a model that has one.
    pub fn capped(self, cap: Cap) -> Self {
        let model = Some(match self.model {
            Some(model) if rank(model) <= rank(cap.model) => model,
            _ => cap.model,
        });
        let effort = Some(match self.effort {
            Some(effort) if effort <= cap.effort => effort,
            _ => cap.effort,
        });
        Self {
            model,
            effort,
            context: self.context,
        }
        .fitted()
    }

    /// `self` with a long context dropped where the model has none.
    pub fn fitted(self) -> Self {
        let long_ok = matches!(
            self.model,
            Some(AgentModel::Fable | AgentModel::Opus | AgentModel::Sonnet)
        );
        Self {
            context: match self.context {
                AgentContext::Long if !long_ok => AgentContext::Auto,
                other => other,
            },
            ..self
        }
    }
}

/// Haiku < Sonnet < Opus < Fable, for a ceiling.
pub(crate) fn rank(model: AgentModel) -> u8 {
    match model {
        AgentModel::Haiku => 0,
        AgentModel::Sonnet => 1,
        AgentModel::Opus => 2,
        AgentModel::Fable => 3,
    }
}

/// The most a task's coordinator may give its parts (Settings > Agents,
/// "Auto, at most").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cap {
    pub model: AgentModel,
    pub effort: AgentEffort,
}

/// Who set a session's [`Level`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LevelBy {
    /// In the task's menu, with `/model`, or the model picker: it stays.
    Person,
    /// Settings > Agents, "Always".
    Settings,
    /// The coordinator, for one of its parts; with a reason.
    Coordinator,
    /// Settings' ceiling held the coordinator's or the account's choice.
    Cap,
}

/// Who set a session's level and, from a coordinator, why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelPick {
    pub by: LevelBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

/// The longest reason a coordinator may give, in characters.
pub const MAX_WHY_CHARS: usize = 160;

/// What the person or Settings asked of a task's level, as
/// `orchestration.start` and `coordinator.send` take it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskLevels {
    /// Every session of the task asks for it, and the coordinator's own
    /// picks for its parts are left out. The request's `model`, when set,
    /// fills a missing model here.
    #[serde(default, skip_serializing_if = "Level::is_default")]
    pub fixed: Level,
    /// `fixed` comes from Settings ("Always"), not from the person.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_settings: bool,
    /// Without `fixed`: the most the coordinator may give a part, and what
    /// the coordinator itself runs with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cap: Option<Cap>,
}

impl TaskLevels {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// `self` with the request's `model` where `fixed` has none.
    pub fn with_model(self, model: Option<AgentModel>) -> Self {
        Self {
            fixed: Level {
                model: self.fixed.model.or(model),
                ..self.fixed
            },
            ..self
        }
    }

    /// The level and pick of the task's first session (its coordinator, or
    /// a solo task's worker).
    pub fn first(&self) -> (Level, Option<LevelPick>) {
        let fixed = self.fixed.fitted();
        if !fixed.is_default() {
            let by = if self.from_settings {
                LevelBy::Settings
            } else {
                LevelBy::Person
            };
            return (fixed, Some(LevelPick { by, why: None }));
        }
        match self.cap {
            Some(cap) => (
                Level::default().capped(cap),
                Some(LevelPick {
                    by: LevelBy::Cap,
                    why: None,
                }),
            ),
            None => (Level::default(), None),
        }
    }
}

/// A part's level: the coordinator's `asked` level with its reason, held
/// under `cap`, unless the person or Settings fixed the task's (`fixed`,
/// the coordinator's own pick). Without `asked`, the coordinator's.
pub fn part_level(
    coordinator: Level,
    coordinator_pick: Option<&LevelPick>,
    asked: Option<(Level, String)>,
    cap: Option<Cap>,
) -> (Level, Option<LevelPick>) {
    let fixed =
        coordinator_pick.is_some_and(|p| matches!(p.by, LevelBy::Person | LevelBy::Settings));
    match asked {
        Some((asked, why)) if !fixed => {
            let asked = asked.fitted();
            let held = cap.map_or(asked, |cap| asked.capped(cap));
            let by = if held == asked {
                LevelBy::Coordinator
            } else {
                LevelBy::Cap
            };
            let why: String = why.trim().chars().take(MAX_WHY_CHARS).collect();
            let why = (!why.is_empty()).then_some(why);
            (held, Some(LevelPick { by, why }))
        }
        _ => (coordinator, coordinator_pick.cloned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SONNET_HIGH: Cap = Cap {
        model: AgentModel::Sonnet,
        effort: AgentEffort::High,
    };

    #[test]
    fn a_cap_lowers_what_is_above_it_and_fills_what_is_missing() {
        let opus_max = Level {
            model: Some(AgentModel::Opus),
            effort: Some(AgentEffort::Max),
            context: AgentContext::Long,
        };
        let held = opus_max.capped(SONNET_HIGH);
        assert_eq!(held.model, Some(AgentModel::Sonnet));
        assert_eq!(held.effort, Some(AgentEffort::High));
        assert_eq!(held.context, AgentContext::Long);
        let account = Level::default().capped(SONNET_HIGH);
        assert_eq!(account.model, Some(AgentModel::Sonnet));
        let haiku_low = Level {
            model: Some(AgentModel::Haiku),
            effort: Some(AgentEffort::Low),
            context: AgentContext::Long,
        };
        let kept = haiku_low.capped(SONNET_HIGH);
        assert_eq!(kept.model, Some(AgentModel::Haiku));
        assert_eq!(kept.effort, Some(AgentEffort::Low));
        assert_eq!(
            kept.context,
            AgentContext::Auto,
            "Haiku has no long context"
        );
    }

    #[test]
    fn only_opus_and_sonnet_get_the_long_variant() {
        assert_eq!(
            model_arg(AgentModel::Sonnet, AgentContext::Long),
            "sonnet[1m]"
        );
        assert_eq!(model_arg(AgentModel::Haiku, AgentContext::Long), "haiku");
        assert_eq!(model_arg(AgentModel::Opus, AgentContext::Auto), "opus");
    }

    #[test]
    fn a_fixed_level_wins_over_the_coordinator_and_a_cap_holds_it() {
        let opus = Level {
            model: Some(AgentModel::Opus),
            effort: Some(AgentEffort::High),
            context: AgentContext::Auto,
        };
        let asked = || Some((opus, "Security code: needs the careful model.".to_owned()));
        let person = TaskLevels {
            fixed: Level {
                effort: Some(AgentEffort::Low),
                ..Level::default()
            },
            ..TaskLevels::default()
        };
        let (level, pick) = person.with_model(Some(AgentModel::Haiku)).first();
        assert_eq!(level.model, Some(AgentModel::Haiku));
        assert_eq!(pick.as_ref().map(|p| p.by), Some(LevelBy::Person));
        let (part, part_pick) = part_level(level, pick.as_ref(), asked(), None);
        assert_eq!((part, part_pick), (level, pick));

        let capped = TaskLevels {
            cap: Some(SONNET_HIGH),
            ..TaskLevels::default()
        };
        let (level, pick) = capped.first();
        assert_eq!(level.model, Some(AgentModel::Sonnet));
        let (part, part_pick) = part_level(level, pick.as_ref(), asked(), capped.cap);
        assert_eq!(part.model, Some(AgentModel::Sonnet));
        assert_eq!(part_pick.as_ref().map(|p| p.by), Some(LevelBy::Cap));

        let (level, pick) = TaskLevels::default().first();
        assert_eq!((level, &pick), (Level::default(), &None));
        let (part, part_pick) = part_level(level, None, asked(), None);
        assert_eq!(part, opus);
        let part_pick = part_pick.expect("the coordinator's pick");
        assert_eq!(part_pick.by, LevelBy::Coordinator);
        assert_eq!(
            part_pick.why.as_deref(),
            Some("Security code: needs the careful model.")
        );
        assert_eq!(part_level(level, None, None, None), (level, None));
    }
}
