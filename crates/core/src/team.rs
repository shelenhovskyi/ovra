//! How a project's Coordinator works (`team.*`, ADR 0033,
//! `docs/specs/coordinator-setup.md`): the person's agent templates and the
//! project's, who does what, pace and the computer's share.

mod file;
pub(crate) mod parts;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use crate::Core;
use crate::path::RelPath;
use crate::protocol::agents::{AgentKind, AgentSettings, ProjectAgentConfig};
use crate::protocol::fs::FileBody;
use crate::protocol::projects::ProjectId;
use crate::protocol::team::{
    Does, Listed, More, Place, Setup, Steps, TeamEvent, TeamRequest, TeamResponse, Template,
};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};

/// Where a project keeps its templates.
pub(crate) const DIR: &str = ".ovra/agents";
const MAX_NAME: usize = 40;
const MAX_WHEN: usize = 200;
const MAX_EXCEPTION_WHEN: usize = 80;
const MAX_INSTRUCTIONS: usize = 20_000;
const MAX_SKILLS: usize = 20;
const MAX_EXCEPTIONS: usize = 8;
/// Templates read from a project's folder, and kept per person.
const MAX_TEMPLATES: usize = 50;
/// Bigger template files are listed with a problem, not read.
const MAX_FILE_BYTES: u64 = 64 << 10;
/// The most "Done means" lines, and the longest.
const MAX_DONE: usize = 8;
const MAX_DONE_LINE: usize = 200;

type Result<T> = std::result::Result<T, ProtocolError>;

pub(crate) async fn handle(core: &Core, request: TeamRequest) -> Result<Response> {
    match request {
        TeamRequest::Get { project } => Ok(Response::Team(TeamResponse::Setup(
            setup(core, &project).await?,
        ))),
        TeamRequest::SaveTemplate {
            project,
            place,
            template,
        } => {
            let template = checked(template)?;
            match place {
                Place::Personal => {
                    core.project_store().get(&project)?;
                    crate::agents::change_settings(core.project_store(), |s| {
                        save_personal(s, template)
                    })?;
                    changed(core, None);
                }
                Place::Project => {
                    let root = core.root(&project)?;
                    let held = held_trust(core, &project, &root).await;
                    write_project(core, root.clone(), &template).await?;
                    keep_trust(core, &project, root, held).await?;
                    changed(core, Some(project));
                }
            }
            Ok(ok())
        }
        TeamRequest::RemoveTemplate {
            project,
            place,
            name,
        } => {
            match place {
                Place::Personal => {
                    core.project_store().get(&project)?;
                    crate::agents::change_settings(core.project_store(), |s| {
                        s.templates.retain(|t| t.name != name);
                        Ok(())
                    })?;
                    changed(core, None);
                }
                Place::Project => {
                    check_name(&name)?;
                    let root = core.root(&project)?;
                    let rel = rel_of(&name)?;
                    let held = held_trust(core, &project, &root).await;
                    match core.fs_service().trash(root.clone(), vec![rel]).await {
                        Err(e) if e.code != ErrorCode::NotFound => return Err(e),
                        _ => {}
                    }
                    keep_trust(core, &project, root, held).await?;
                    changed(core, Some(project));
                }
            }
            Ok(ok())
        }
        TeamRequest::SetSteps { project, steps } => {
            let steps = checked_steps(steps)?;
            core.project_store().get(&project)?;
            crate::agents::change_settings(core.project_store(), |s| {
                if steps == Steps::default() {
                    s.team.remove(&project);
                } else {
                    s.team.insert(project.clone(), steps);
                }
                Ok(())
            })?;
            changed(core, Some(project));
            Ok(ok())
        }
        TeamRequest::SetPace { project, pace } => {
            core.project_store().get(&project)?;
            crate::agents::change_settings(core.project_store(), |s| {
                if pace == Default::default() {
                    s.pace.remove(&project);
                } else {
                    s.pace.insert(project.clone(), pace);
                }
                Ok(())
            })?;
            changed(core, Some(project));
            Ok(ok())
        }
        TeamRequest::SetCloud { project, on } => {
            let root = core.root(&project)?;
            if on {
                on_github(core, root).await?;
            }
            crate::agents::change_settings(core.project_store(), |s| {
                if on {
                    s.cloud.insert(project.clone());
                } else {
                    s.cloud.remove(&project);
                }
                Ok(())
            })?;
            changed(core, Some(project));
            Ok(ok())
        }
        TeamRequest::SetMore { project, more } => {
            let more = checked_more(more)?;
            let merge_chosen = more.merge.is_some();
            core.project_store().get(&project)?;
            crate::agents::change_settings(core.project_store(), |s| {
                if more.is_default() {
                    s.more.remove(&project);
                } else {
                    s.more.insert(project.clone(), more);
                }
                Ok(())
            })?;
            if merge_chosen {
                crate::orchestration::merge_setting_chosen(core, &project);
            }
            changed(core, Some(project));
            Ok(ok())
        }
        TeamRequest::SetComputer { computer } => {
            crate::orchestration::set_computer(core, computer)?;
            changed(core, None);
            Ok(ok())
        }
    }
}

/// Refused unless `root`'s `origin` is on github.com: Claude's cloud
/// sessions clone from GitHub and push back only there (ADR 0035).
pub(crate) async fn on_github(core: &Core, root: PathBuf) -> Result<()> {
    let status = core.forge().status(root, "origin".into()).await?;
    if status.host.as_deref() == Some("github.com") {
        Ok(())
    } else {
        Err(ProtocolError::new(
            ErrorCode::Conflict,
            "parts run in the cloud only for a project whose origin is on github.com",
        ))
    }
}

/// Sets how `project` merges its tasks' pull requests: the person's
/// answer to Ovra's merge question (`docs/specs/pr-first.md`).
pub(crate) fn set_merge(
    core: &Core,
    project: &ProjectId,
    merge: crate::protocol::team::MergeRule,
) -> Result<()> {
    crate::agents::change_settings(core.project_store(), |s| {
        s.more.entry(project.clone()).or_default().merge = Some(merge);
        Ok(())
    })?;
    changed(core, Some(project.clone()));
    Ok(())
}

fn ok() -> Response {
    Response::Ok(OkResponse::Ok)
}

fn changed(core: &Core, project: Option<ProjectId>) {
    core.emit(TeamEvent::Changed { project });
}

/// `project`'s setup: the project's templates first (only when the person
/// trusts it), then the person's own.
pub(crate) async fn setup(core: &Core, project: &ProjectId) -> Result<Setup> {
    let root = core.root(project)?;
    let settings = core.project_store().agent_settings()?;
    let trusted = core.project_store().trusted_config(project)?.is_some();
    let held = trust_holds(core, project, &root).await;
    let mut templates = project_templates(core, root.clone()).await;
    // Read under the trust checked before and after: a file changed
    // meanwhile is not used.
    let held = held && trust_holds(core, project, &root).await;
    if !held {
        let why = if trusted {
            "Used once you trust this project's changed settings."
        } else {
            "Used once you trust this project."
        };
        for listed in &mut templates {
            listed.problem.get_or_insert_with(|| why.into());
        }
    }
    let own: Vec<String> = templates
        .iter()
        .filter(|t| t.problem.is_none())
        .map(|t| t.template.name.clone())
        .collect();
    templates.extend(settings.templates.iter().cloned().map(|template| {
        Listed {
            problem: own
                .contains(&template.name)
                .then(|| "This project's template of the same name is used.".into()),
            place: Place::Personal,
            template,
        }
    }));
    Ok(Setup {
        templates,
        steps: settings.team.get(project).cloned().unwrap_or_default(),
        pace: settings.pace.get(project).copied().unwrap_or_default(),
        computer: settings.computer,
        agents_at_once: settings.max_working,
        cloud: settings.cloud.contains(project),
        more: settings.more.get(project).cloned().unwrap_or_default(),
    })
}

/// Whether the person trusts `project` and its settings, `.ovra/agents`
/// included, are still exactly what they trusted: a pulled commit can
/// change a template after the person trusted the project.
async fn trust_holds(core: &Core, project: &ProjectId, root: &std::path::Path) -> bool {
    held_trust(core, project, root).await.is_some()
}

/// The person's trust record of `project` while it holds.
async fn held_trust(
    core: &Core,
    project: &ProjectId,
    root: &std::path::Path,
) -> Option<ProjectAgentConfig> {
    let trusted = core.project_store().trusted_config(project).ok()??;
    let current = core
        .agents_ctx()
        .runtime
        .project_config(root.to_path_buf())
        .await;
    current
        .is_ok_and(|c| c.fingerprint == trusted.fingerprint)
        .then_some(trusted)
}

/// The person changed a template of a project whose trust `held` before:
/// what they wrote themselves stays trusted.
async fn keep_trust(
    core: &Core,
    project: &ProjectId,
    root: PathBuf,
    held: Option<ProjectAgentConfig>,
) -> Result<()> {
    let Some(held) = held else { return Ok(()) };
    let current = core.agents_ctx().runtime.project_config(root).await?;
    // The person withdrew or changed trust meanwhile: theirs stands.
    if core.project_store().trusted_config(project)? == Some(held) {
        core.project_store().set_trusted(project, Some(current))?;
    }
    Ok(())
}

async fn project_templates(core: &Core, root: PathBuf) -> Vec<Listed> {
    let fs = core.fs_service();
    let Ok(dir) = RelPath::parse(DIR) else {
        return Vec::new();
    };
    let Ok(listing) = fs.list_dir(root.clone(), dir).await else {
        return Vec::new();
    };
    let mut names: Vec<String> = listing
        .entries
        .into_iter()
        .filter(|e| e.kind == crate::protocol::fs::EntryKind::File)
        .filter_map(|e| e.name.strip_suffix(".md").map(str::to_owned))
        .collect();
    names.sort();
    names.truncate(MAX_TEMPLATES);
    let mut out = Vec::new();
    for name in names {
        let empty = Template {
            name: name.clone(),
            ..file::empty()
        };
        let problem = |why: String| Listed {
            place: Place::Project,
            template: empty.clone(),
            problem: Some(why),
        };
        if check_name(&name).is_err() {
            out.push(problem(
                "Its file name is not a template name: use a-z, 0-9 and -.".into(),
            ));
            continue;
        }
        let Ok(rel) = rel_of(&name) else { continue };
        let listed = match fs.read_file(root.clone(), rel).await {
            Err(e) => problem(format!("Could not be read: {}", e.message)),
            Ok(f) if f.size > MAX_FILE_BYTES => problem("Too big to read here.".into()),
            Ok(f) => match f.body {
                FileBody::Text { text } => match file::parse(&name, &text).and_then(checked) {
                    Ok(template) => Listed {
                        place: Place::Project,
                        template,
                        problem: None,
                    },
                    Err(e) => problem(e.message),
                },
                _ => problem("Not a text file.".into()),
            },
        };
        out.push(listed);
    }
    out
}

async fn write_project(core: &Core, root: PathBuf, template: &Template) -> Result<()> {
    let fs = core.fs_service();
    let rel = rel_of(&template.name)?;
    let text = file::render(template);
    match fs.read_file(root.clone(), rel.clone()).await {
        Ok(_) => fs.write_file(root, rel, text, None).await.map(drop),
        Err(e) if e.code == ErrorCode::NotFound => {
            fs.create_file(root, rel, text.into_bytes()).await
        }
        Err(e) => Err(e),
    }
}

fn rel_of(name: &str) -> Result<RelPath> {
    RelPath::parse(&format!("{DIR}/{name}.md"))
}

fn save_personal(settings: &mut AgentSettings, template: Template) -> Result<()> {
    if let Some(at) = settings
        .templates
        .iter()
        .position(|t| t.name == template.name)
    {
        settings.templates[at] = template;
    } else if settings.templates.len() >= MAX_TEMPLATES {
        return Err(bad(format!("at most {MAX_TEMPLATES} templates")));
    } else {
        settings.templates.push(template);
    }
    Ok(())
}

fn bad(why: impl Into<String>) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}

fn check_name(name: &str) -> Result<()> {
    let mut chars = name.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest_ok = chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !first_ok || !rest_ok || name.len() > MAX_NAME {
        return Err(bad(
            "a template name is 1 to 40 of a-z, 0-9 and -, starting with a letter or digit",
        ));
    }
    Ok(())
}

/// Text the person reads and agents get: characters that reverse or hide
/// text go; `line` refuses line breaks.
fn clean(text: &str, line: bool, max: usize, what: &str) -> Result<String> {
    let text: String = text
        .chars()
        .filter(|c| !crate::untrusted::hides_text(*c))
        .collect();
    let text = text.trim().to_owned();
    let controls = text
        .chars()
        .any(|c| c.is_control() && (line || !matches!(c, '\n' | '\t' | '\r')));
    if controls || text.chars().count() > max {
        let lines = if line { "one line of " } else { "" };
        return Err(bad(format!("{what} is {lines}at most {max} characters")));
    }
    Ok(text)
}

/// `template` as Ovra keeps it, or why it cannot be.
pub(crate) fn checked(mut template: Template) -> Result<Template> {
    check_name(&template.name)?;
    template.when = clean(&template.when, true, MAX_WHEN, "when")?;
    template.instructions = clean(
        &template.instructions,
        false,
        MAX_INSTRUCTIONS,
        "instructions",
    )?;
    if template.skills.len() > MAX_SKILLS {
        return Err(bad(format!("at most {MAX_SKILLS} skills")));
    }
    for skill in &template.skills {
        check_name(skill).map_err(|_| bad("a skill is named with a-z, 0-9 and -"))?;
    }
    if template.agent != AgentKind::Claude
        && (template.model.is_some() || template.effort.is_some())
    {
        return Err(bad("only a Claude template chooses its model and effort"));
    }
    if template.does == Does::Plans && template.agent != AgentKind::Claude {
        return Err(bad("only Claude plans tasks for now"));
    }
    if template.agent == AgentKind::ClaudeCloud && template.does != Does::Builds {
        return Err(bad("a cloud template only does parts that change files"));
    }
    if template.does == Does::Plans && template.access.is_some() {
        return Err(bad("a template that plans runs at its task's access"));
    }
    if let Some(fallback) = &template.fallback {
        if fallback == &template.name {
            return Err(bad("a template is not its own fallback"));
        }
        check_name(fallback)?;
    }
    Ok(template)
}

fn checked_steps(mut steps: Steps) -> Result<Steps> {
    for name in [&steps.plans, &steps.parts, &steps.checks]
        .into_iter()
        .flatten()
    {
        check_name(name)?;
    }
    if steps.exceptions.len() > MAX_EXCEPTIONS {
        return Err(bad(format!("at most {MAX_EXCEPTIONS} exceptions")));
    }
    for exception in &mut steps.exceptions {
        exception.when = clean(&exception.when, true, MAX_EXCEPTION_WHEN, "an exception")?;
        if exception.when.is_empty() {
            return Err(bad("say when the exception applies"));
        }
        check_name(&exception.template)?;
    }
    Ok(steps)
}

/// `more` as Ovra keeps it: lines trimmed, empty ones and Sonnet dropped.
fn checked_more(mut more: More) -> Result<More> {
    if more
        .leave_for_me
        .is_some_and(|p| ![10, 20, 30].contains(&p))
    {
        return Err(bad("leave 10, 20 or 30 percent of the plan"));
    }
    if more.check_in_after.is_some_and(|h| ![1, 2, 4].contains(&h)) {
        return Err(bad("check in after 1, 2 or 4 hours"));
    }
    if let Some(name) = &more.at_limit {
        check_name(name)?;
    }
    if let Some(zone) = &more.time_zone
        && !crate::schedules::time::known_zone(zone)
    {
        return Err(bad("an unknown time zone"));
    }
    if let Some(quiet) = &more.quiet {
        let (from, to) = (
            crate::schedules::time::parse(&quiet.from),
            crate::schedules::time::parse(&quiet.to),
        );
        if from.is_none() || to.is_none() || from == to {
            return Err(bad("quiet hours are two times of day apart, as HH:MM"));
        }
        if more.time_zone.is_none() {
            return Err(bad("quiet hours need the person's time zone"));
        }
    }
    if more.done_means.len() > MAX_DONE {
        return Err(bad(format!("at most {MAX_DONE} lines of what done means")));
    }
    let mut lines = Vec::new();
    for line in &more.done_means {
        let line = clean(line, true, MAX_DONE_LINE, "a line of what done means")?;
        if !line.is_empty() {
            lines.push(line);
        }
    }
    more.done_means = lines;
    Ok(more)
}
