//! How a task uses its project's team (ADR 0033): which agent, level,
//! access and instructions a part starts with, and what the lead is told.

use std::path::PathBuf;

use crate::Core;
use crate::protocol::agents::{AgentKind, SetupState};
use crate::protocol::levels::Level;
use crate::protocol::policy::AccessLevel;
use crate::protocol::projects::ProjectId;
use crate::protocol::team::{Does, Setup, Template};
use crate::protocol::{ErrorCode, ProtocolError};

/// Fallbacks followed before Claude takes the part.
const MAX_HOPS: usize = 3;

/// How a part starts from a template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Part {
    /// The template the part runs as, after any fallback.
    pub(crate) template: String,
    pub(crate) agent: AgentKind,
    /// The template's model and effort, for a Claude part; `None` leaves
    /// the level to the lead.
    pub(crate) level: Option<Level>,
    /// At most this level.
    pub(crate) access: Option<AccessLevel>,
    /// Ovra's message after the lead's task text.
    pub(crate) note: String,
    /// Why it runs on another agent than its template says, for the board.
    pub(crate) fell_back: Option<String>,
}

/// The part's start from `asked` (the lead's `template`) or the project's
/// default for parts. `None`: no template, a Claude part as before ADR 0033.
pub(crate) async fn for_part(
    core: &Core,
    project: &ProjectId,
    asked: Option<&str>,
) -> Result<Option<Part>, ProtocolError> {
    let setup = super::setup(core, project).await?;
    let name = match asked {
        Some(name) => name.to_owned(),
        None => match &setup.steps.parts {
            Some(name) => name.clone(),
            None => return Ok(None),
        },
    };
    let Some(first) = usable(&setup, &name) else {
        if asked.is_none() {
            // The person's default is gone or broken: the part runs as
            // before, and the setup page shows the problem.
            tracing::warn!(template = %name, "the parts' template is not usable");
            return Ok(None);
        }
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!(
                "there is no usable template {name}; this project's are: {}",
                names(&setup, |d| matches!(d, Does::Builds | Does::Researches)),
            ),
        ));
    };
    if matches!(first.does, Does::Plans | Does::Checks) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("{name} does not do parts; give a part a template that builds or researches"),
        ));
    }
    let mut runs = first.clone();
    let mut why = None;
    for _ in 0..MAX_HOPS {
        if runs.agent == AgentKind::Claude {
            break;
        }
        let Some(problem) = not_ready(core, runs.agent).await else {
            break;
        };
        why.get_or_insert(problem);
        match runs.fallback.as_deref() {
            Some(next) if next != "claude" => match usable(&setup, next) {
                Some(next) if !matches!(next.does, Does::Plans | Does::Checks) => {
                    runs = next.clone();
                }
                _ => runs = claude_as(first),
            },
            _ => runs = claude_as(first),
        }
    }
    if runs.agent != AgentKind::Claude && not_ready(core, runs.agent).await.is_some() {
        runs = claude_as(first);
    }
    let fell_back = why.map(|why| {
        format!(
            "{} runs on {}: {} {why}",
            first.name,
            agent_name(runs.agent),
            agent_name(first.agent)
        )
    });
    Ok(Some(Part {
        template: runs.name.clone(),
        agent: runs.agent,
        level: level_of(&runs),
        access: runs.access,
        note: note(&runs),
        fell_back,
    }))
}

/// The lead's template, when the project names one: its level when no one
/// set the task's, and the team as data for its first message.
pub(crate) async fn for_lead(core: &Core, project: &ProjectId) -> Option<(Option<Level>, String)> {
    let setup = super::setup(core, project).await.ok()?;
    let usable: Vec<&Template> = setup
        .templates
        .iter()
        .filter(|t| t.problem.is_none())
        .map(|t| &t.template)
        .collect();
    let lead = setup.steps.plans.as_deref().and_then(|name| {
        usable
            .iter()
            .find(|t| t.name == name && t.does == Does::Plans)
    });
    let parts: Vec<&&Template> = usable
        .iter()
        .filter(|t| matches!(t.does, Does::Builds | Does::Researches))
        .collect();
    if lead.is_none() && parts.is_empty() {
        return None;
    }
    let mut text = String::from(
        "<team>\nThe person's agent templates for parts. Give each part the template that \
         fits with `spawn_agent`'s `template`; a part without one gets the default. Do not \
         set `model` or `effort` for a template on another agent than Claude.\n",
    );
    for template in &parts {
        text.push_str(&format!(
            "- {}: {}, {}{}\n",
            template.name,
            agent_name(template.agent),
            does_words(template.does),
            if template.when.is_empty() {
                String::new()
            } else {
                format!("; when: {}", template.when)
            }
        ));
    }
    if let Some(default) = &setup.steps.parts {
        text.push_str(&format!("Default for parts: {default}.\n"));
    }
    for exception in &setup.steps.exceptions {
        text.push_str(&format!(
            "For {}: {}.\n",
            exception.when, exception.template
        ));
    }
    text.push_str("</team>");
    let mut level = None;
    if let Some(lead) = lead {
        level = level_of(lead);
        if !lead.instructions.is_empty() {
            text.push_str(&format!(
                "\n<template name=\"{}\">\n{}\n</template>",
                lead.name,
                inside(&lead.instructions)
            ));
        }
    }
    Some((level, text))
}

/// The lower of two access levels.
pub(crate) fn lower(a: AccessLevel, b: AccessLevel) -> AccessLevel {
    if rank(a) <= rank(b) { a } else { b }
}

fn rank(level: AccessLevel) -> u8 {
    match level {
        AccessLevel::AskFirst => 0,
        AccessLevel::EditFiles => 1,
        AccessLevel::WorkAlone => 2,
        AccessLevel::Auto => 3,
        AccessLevel::FullAccess => 4,
        AccessLevel::Bypass => 5,
    }
}

fn usable<'a>(setup: &'a Setup, name: &str) -> Option<&'a Template> {
    setup
        .templates
        .iter()
        .find(|t| t.problem.is_none() && t.template.name == name)
        .map(|t| &t.template)
}

fn names(setup: &Setup, does: impl Fn(Does) -> bool) -> String {
    let names: Vec<&str> = setup
        .templates
        .iter()
        .filter(|t| t.problem.is_none() && does(t.template.does))
        .map(|t| t.template.name.as_str())
        .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(", ")
    }
}

/// `template`'s work on Claude, at the lead's level.
fn claude_as(template: &Template) -> Template {
    Template {
        agent: AgentKind::Claude,
        model: None,
        effort: None,
        fallback: None,
        ..template.clone()
    }
}

/// Why `agent` cannot take a part now, or `None` when it can.
async fn not_ready(core: &Core, agent: AgentKind) -> Option<String> {
    let path = core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.path(agent).map(PathBuf::from));
    let setup = core.agents_ctx().runtime.setup(agent, path, None).await;
    match setup.state {
        SetupState::Ready => None,
        SetupState::NotFound => Some("is not installed".into()),
        SetupState::Broken { .. } => Some("could not be checked".into()),
        _ => Some("is not signed in".into()),
    }
}

fn level_of(template: &Template) -> Option<Level> {
    (template.agent == AgentKind::Claude && (template.model.is_some() || template.effort.is_some()))
        .then(|| Level {
            model: template.model,
            effort: template.effort,
            ..Level::default()
        })
}

/// Ovra's message to a part made from `template`.
fn note(template: &Template) -> String {
    let mut text = format!("<template name=\"{}\">\n", template.name);
    if template.does == Does::Researches {
        text.push_str("Only read and report what you found; change no files.\n");
    }
    if !template.skills.is_empty() {
        text.push_str(&format!(
            "Use these skills: {}.\n",
            template.skills.join(", ")
        ));
    }
    if !template.instructions.is_empty() {
        text.push_str(&inside(&template.instructions));
        text.push('\n');
    }
    text.push_str("</template>");
    text
}

fn agent_name(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Claude => "Claude",
        AgentKind::Gemini => "Gemini",
        AgentKind::Codex => "Codex",
    }
}

fn does_words(does: Does) -> &'static str {
    match does {
        Does::Plans => "plans",
        Does::Builds => "changes files",
        Does::Checks => "checks",
        Does::Researches => "only reads",
    }
}

/// `text` as it can stand inside `<template>` marks without closing them.
fn inside(text: &str) -> String {
    text.replace("</template", "&lt;/template")
}
