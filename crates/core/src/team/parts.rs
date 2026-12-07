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
    let Some(first) = usable(&setup, &name).filter(|t| asked.is_some() || builds(t)) else {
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
                names(&setup),
            ),
        ));
    };
    if !builds(first) {
        // Research parts would need a read-only session (ADR 0013); until
        // then a part only builds.
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!(
                "{name} does not build; give a part one of: {}",
                names(&setup)
            ),
        ));
    }
    let mut runs = first.clone();
    let mut why = None;
    for _ in 0..MAX_HOPS {
        if runs.agent == AgentKind::Claude {
            break;
        }
        let Some(problem) = not_ready(core, project, runs.agent).await else {
            break;
        };
        why.get_or_insert(problem);
        match runs.fallback.as_deref() {
            Some(next) if next != "claude" => match usable(&setup, next) {
                Some(next) if builds(next) => runs = next.clone(),
                _ => runs = claude_as(first),
            },
            _ => runs = claude_as(first),
        }
    }
    if runs.agent != AgentKind::Claude && not_ready(core, project, runs.agent).await.is_some() {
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
        // Never above the template the lead named, whatever ran instead.
        access: match (first.access, runs.access) {
            (Some(a), Some(b)) => Some(lower(a, b)),
            (a, b) => a.or(b),
        },
        note: note(&runs),
        fell_back,
    }))
}

/// The template a new part runs on instead of Claude while Claude waits
/// for its plan's limit in `project` ("When Claude hits its limit", More
/// settings); `None` when nothing waits or the setting is Wait.
pub(crate) fn at_limit(core: &Core, project: &ProjectId) -> Option<String> {
    let settings = core.project_store().agent_settings().ok()?;
    let name = settings.more.get(project)?.at_limit.clone()?;
    let waits = core
        .sessions()
        .list(project)
        .iter()
        .any(|s| s.agent == AgentKind::Claude && s.plan_wait_ms.is_some() && !s.wait_retry);
    waits.then_some(name)
}

/// The project's checker, when its "Checks before Keep" step names one:
/// its agent, or Claude when that one is not ready, its level and its
/// instructions (`docs/specs/coordinator-setup.md`). `Ok(None)`: the step
/// is not set; an error says why the set one cannot run.
pub(crate) async fn for_check(core: &Core, project: &ProjectId) -> Result<Option<Part>, String> {
    let setup = super::setup(core, project).await.map_err(|e| e.message)?;
    let Some(name) = setup.steps.checks.as_deref() else {
        return Ok(None);
    };
    let first = usable(&setup, name)
        .filter(|t| t.does == Does::Checks)
        .ok_or_else(|| format!("its template {name} is missing or cannot be used"))?;
    let mut runs = first.clone();
    let mut fell_back = None;
    if runs.agent != AgentKind::Claude
        && let Some(why) = not_ready(core, project, runs.agent).await
    {
        fell_back = Some(format!(
            "{} runs on Claude: {} {why}",
            first.name,
            agent_name(first.agent)
        ));
        runs = claude_as(first);
    }
    Ok(Some(Part {
        template: runs.name.clone(),
        agent: runs.agent,
        level: level_of(&runs),
        access: None,
        note: note(&runs),
        fell_back,
    }))
}

/// What the lead starts with from the project's team.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Lead {
    /// Its template's level, for when no one set the task's.
    pub(crate) level: Option<Level>,
    /// The team as data for its first message.
    pub(crate) text: String,
}

/// The lead's start, when the project has a team.
pub(crate) async fn for_lead(core: &Core, project: &ProjectId) -> Option<Lead> {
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
    let parts: Vec<&&Template> = usable.iter().filter(|t| builds(t)).collect();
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
            "- {}: {}{}\n",
            template.name,
            agent_name(template.agent),
            if template.when.is_empty() {
                String::new()
            } else {
                format!("; when: {}", inside(&template.when))
            }
        ));
    }
    if let Some(default) = &setup.steps.parts {
        text.push_str(&format!("Default for parts: {default}.\n"));
    }
    for exception in setup
        .steps
        .exceptions
        .iter()
        .filter(|e| usable.iter().any(|t| t.name == e.template && builds(t)))
    {
        text.push_str(&format!(
            "For {}: {}.\n",
            inside(&exception.when),
            exception.template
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
    Some(Lead { level, text })
}

/// The person's lines of what done means for every task of `project`
/// (More settings), as a task's first agent reads them; `None` without any.
pub(crate) fn done_means(core: &Core, project: &ProjectId) -> Option<String> {
    let lines = done_lines(core, project)?;
    Some(format!(
        "<done-means>\nThe person's lines of what done means for every task in this project. \
         Meet each before you ask for review; where one cannot be met, say which and why.\n\
         {lines}\n</done-means>"
    ))
}

/// The lines of what done means, one `- ` line each, `<` escaped.
pub(crate) fn done_lines(core: &Core, project: &ProjectId) -> Option<String> {
    let settings = core.project_store().agent_settings().ok()?;
    let lines = &settings.more.get(project)?.done_means;
    (!lines.is_empty()).then(|| {
        lines
            .iter()
            .map(|l| format!("- {}", inside(l)))
            .collect::<Vec<_>>()
            .join("\n")
    })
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

fn builds(template: &Template) -> bool {
    template.does == Does::Builds
}

/// The templates a part can start from.
fn names(setup: &Setup) -> String {
    let names: Vec<&str> = setup
        .templates
        .iter()
        .filter(|t| t.problem.is_none() && builds(&t.template))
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
async fn not_ready(core: &Core, project: &ProjectId, agent: AgentKind) -> Option<String> {
    // A cloud part needs the project's switch, then Claude's own program
    // and sign-in (ADR 0035).
    let agent = if agent == AgentKind::ClaudeCloud {
        let on = core
            .project_store()
            .agent_settings()
            .is_ok_and(|s| s.cloud.contains(project));
        if !on {
            return Some("is off for this project".into());
        }
        AgentKind::Claude
    } else {
        agent
    };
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

pub(crate) fn agent_name(agent: AgentKind) -> &'static str {
    match agent {
        AgentKind::Claude => "Claude",
        AgentKind::Gemini => "Gemini",
        AgentKind::Codex => "Codex",
        AgentKind::ClaudeCloud => "Claude in the cloud",
    }
}

/// The person's `text` as it can stand inside Ovra's `<team>` and
/// `<template>` marks: no mark of any case can close them or pose as one.
fn inside(text: &str) -> String {
    crate::provenance::escaped(text)
}
