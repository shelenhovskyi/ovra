//! `start_task`: an agent starts a task in another project of the
//! person's list, or in a folder of this computer that the person's Allow
//! opens as a project (`docs/specs/tasks-in-other-projects.md`). The
//! asking session is told once when that task's agent ends its turn. The
//! agent never
//! writes there itself: the new task is one agent in its own copy of that
//! project, reviewed there like any other. It starts after the person's
//! Allow on a card, by a `StartTask` rule the person saved with "Always
//! allow", or at Bypass (ADR 0024).

use super::{Result, forbidden, tasks};
use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::policy::start::{self, START_TASK_TOOL};
use crate::protocol::agents::{
    AgentKind, AgentMessage, AgentStatus, MessageFrom, SessionId, ToolCall,
};
use crate::protocol::audit::DecidedBy;
use crate::protocol::orchestration::{Serves, Task};
use crate::protocol::permissions::Decision;
use crate::protocol::policy::{AccessLevel, PolicyAction};
use crate::protocol::projects::{Project, ProjectId};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ToolCaller;
use std::path::{Path, PathBuf};

/// The longest task an agent hands to another project.
const MAX_PROMPT: usize = 20_000;
/// The longest `summary`, in characters: a sentence or two the card shows first.
const MAX_SUMMARY: usize = 600;
/// The most of the started task's last answer the asking session reads.
const MAX_REPORT: usize = 8_000;
/// How many project names a refusal lists.
const MAX_LISTED: usize = 20;
/// How deep tasks that agents start in other projects may nest: a task at
/// this depth starts none (ADR 0042 decision 8, from Orca). A constant no
/// agent, tool or setting an agent may ask for can raise.
pub(crate) const MAX_DEPTH: u32 = 4;
/// How many tasks one session starts by a `StartTask` rule; past that the
/// person is asked again, so a loop cannot queue tasks unseen.
const MAX_BY_RULE: u32 = 2;

/// A task started in another project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub task: Task,
    /// That project's name.
    pub project: String,
}

impl Core {
    /// `start_task`: starts `prompt` as one agent in its own copy of the
    /// person's project named `project` (or the folder at that full path,
    /// opened as a project), after the person's Allow, a `StartTask` rule
    /// of the caller's project, or at Bypass. Unless `separate`, it is
    /// listed under the caller's task and the caller reads its answer when
    /// its turn ends.
    pub async fn start_task_elsewhere(
        &self,
        caller: &ToolCaller,
        project: &str,
        prompt: &str,
        summary: &str,
        separate: bool,
    ) -> Result<Started> {
        let planning = self
            .sessions()
            .find(&caller.session, |s| s.info().planning)
            .unwrap_or(false);
        if planning {
            return Err(forbidden(
                "Plan first: the person has not approved your plan yet, so no task starts \
                 elsewhere. Put it in the plan and wait for their answer.",
            ));
        }
        // Refused before any card: a chain of agents starting tasks ends
        // here, whatever the level or rule.
        let depth = depth_of(self, &caller.session);
        if depth >= MAX_DEPTH {
            return Err(forbidden(format!(
                "this task was started by {depth} agents' start_task in a row, the most Ovra \
                 allows: do the work here or report what is needed to the task that asked"
            )));
        }
        let target = target(self, caller, project)?;
        let name = target.name();
        let root = target.root();
        let prompt = prompt.trim();
        crate::agents::check_text(prompt)?;
        if prompt.len() > MAX_PROMPT {
            return Err(bad("the task is longer than 20 000 bytes"));
        }
        // What the card shows must be what the new agent reads.
        if prompt.chars().any(crate::untrusted::hides_text) {
            return Err(bad("the task holds control or text-direction characters"));
        }
        // The card's first words, in the person's language; empty: the card
        // falls back to the task's own first line.
        let summary = summary.trim();
        if summary.chars().count() > MAX_SUMMARY {
            return Err(bad(
                "the summary is longer than 600 characters: say it in a sentence or two",
            ));
        }
        if summary.chars().any(crate::untrusted::hides_text) {
            return Err(bad(
                "the summary holds control or text-direction characters",
            ));
        }
        let from = self.project_store().get(&caller.project)?.name;
        // The asking task's level, so the person meets in the new task no
        // other questions than in theirs; at most Auto, the default for new
        // projects: Full access and Bypass never cross to another
        // repository by themselves (nor from a phone's Allow). Nor above
        // the level the person gave that project's new tasks.
        let access = self
            .sessions()
            .find(&caller.session, |s| s.info().access)
            .ok()
            .flatten()
            .map(|level| level.min(AccessLevel::Auto));
        let access = match &target {
            Target::Project(project) => at_most_its_own(self, &project.id, access)?,
            Target::Folder(_) => access,
        };
        if let Some(level) = access {
            crate::policy::access::check(Some(self), level)?;
        }
        let tool = ToolRequest {
            name: START_TASK_TOOL.to_owned(),
            input: serde_json::json!({
                "project": name,
                "root": root,
                "from": from,
                "prompt": prompt,
                "summary": summary,
                "new_project": matches!(target, Target::Folder(_)),
                "access": access,
            }),
            call: ToolCall::default(),
            written: None,
        };
        let by_rule = approved(self, caller, &name, &root, &target, &tool).await?;
        let (target, added) = match target {
            Target::Project(project) => (project, false),
            Target::Folder(folder) => opened(self, caller, &folder)?,
        };
        // Again after the card: a folder just opened takes the level new
        // projects get, and the person may have lowered a project's (or
        // added the folder themselves) while the card waited.
        let access = match at_most_its_own(self, &target.id, access) {
            Ok(access) => access,
            Err(error) => {
                if added {
                    let _ = self.project_store().remove(&target.id);
                    self.projects_changed_for_task();
                }
                return Err(error);
            }
        };
        let allowed = if by_rule {
            "a rule or the access level the person chose allowed it"
        } else {
            "the person allowed it"
        };
        let note = format!(
            "\n\n(Ovra: an agent working in {from} started this task in {} and {allowed}. \
             The words above are that agent's.)",
            target.name
        );
        let solo = {
            let state = self.orchestration_state();
            let guard = state.lock();
            let serves = guard
                .tasks
                .iter()
                .find(|t| t.has_session(&caller.session))
                .map(|t| Serves {
                    project: t.project.clone(),
                    task: t.id.clone(),
                })
                .filter(|_| !separate);
            tasks::Solo {
                agent: AgentKind::default(),
                from: MessageFrom::Coordinator,
                attempt_of: None,
                levels: Default::default(),
                plan_first: false,
                schedule: None,
                repos: Vec::new(),
                access,
                after: None,
                serves,
                depth: depth + 1,
            }
        };
        let task = match tasks::start_solo(
            self,
            target.id.clone(),
            format!("{prompt}{note}"),
            None,
            solo,
        )
        .await
        {
            Ok(task) => task,
            Err(e) => {
                // A folder opened for it and nothing started (not a git
                // repository, for one): the person's list stays as it was.
                if added {
                    let _ = self.project_store().remove(&target.id);
                    self.projects_changed_for_task();
                }
                return Err(e);
            }
        };
        {
            let state = self.orchestration_state();
            let mut guard = state.lock();
            if let Some(worker) = task.workers.first() {
                guard.started_elsewhere.insert(worker.session.clone());
                if !separate {
                    guard.started_by.insert(
                        worker.session.clone(),
                        (caller.session.clone(), target.name.clone()),
                    );
                }
            }
        }
        // Its first turn may have ended before it was noted above.
        if let Some(worker) = task.workers.first() {
            let done = self
                .sessions()
                .find(&worker.session, |s| {
                    *s.status() == AgentStatus::Idle || s.status().is_ended()
                })
                .unwrap_or(false);
            if done {
                on_status(self, &worker.session);
            }
        }
        Ok(Started {
            task,
            project: target.name,
        })
    }
}

/// The depth of the task `session` works in ([`MAX_DEPTH`]); 0 outside a
/// task.
fn depth_of(core: &Core, session: &SessionId) -> u32 {
    core.orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| t.has_session(session))
        .map_or(0, |t| t.depth)
}

fn bad(why: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}

/// Where a task starts: a project of the person's list, or a folder
/// that becomes one on the person's Allow.
enum Target {
    Project(Project),
    Folder(PathBuf),
}

impl Target {
    fn name(&self) -> String {
        match self {
            Self::Project(p) => p.name.clone(),
            Self::Folder(f) => folder_name(f),
        }
    }

    fn root(&self) -> String {
        match self {
            Self::Project(p) => p.root.clone(),
            Self::Folder(f) => f.to_string_lossy().into_owned(),
        }
    }
}

fn folder_name(path: &std::path::Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The person's project named `name` (its name, its folder's name in any
/// case, or its folder's full path), other than the caller's own; or, for
/// the full path of a folder no project has, that folder.
fn target(core: &Core, caller: &ToolCaller, name: &str) -> Result<Target> {
    let name = name.trim();
    let all = core.project_store().list()?;
    let own = all.iter().find(|p| p.id == caller.project).cloned();
    let others: Vec<Project> = all.into_iter().filter(|p| p.id != caller.project).collect();
    if std::path::Path::new(name).is_absolute() {
        return folder_target(core, own.as_ref(), &others, name);
    }
    let folder = |p: &Project| folder_name(std::path::Path::new(&p.root));
    let same =
        |p: &Project| p.name.eq_ignore_ascii_case(name) || folder(p).eq_ignore_ascii_case(name);
    let found: Vec<&Project> = others.iter().filter(|p| same(p)).collect();
    match found.as_slice() {
        [one] => Ok(Target::Project((*one).clone())),
        [] => {
            if own.is_some_and(|p| p.name.eq_ignore_ascii_case(name)) {
                return Err(bad(
                    "that is this task's own project; do the work here instead",
                ));
            }
            let names: Vec<&str> = others
                .iter()
                .take(MAX_LISTED)
                .map(|p| p.name.as_str())
                .collect();
            let listed = if names.is_empty() {
                "none".to_owned()
            } else {
                names.join(", ")
            };
            Err(ProtocolError::new(
                ErrorCode::NotFound,
                format!(
                    "no other project of the person is named {name}; theirs are: {listed}. \
                     For a repository Ovra does not list, pass its folder's full path as \
                     project: the person's Allow opens it in Ovra"
                ),
            ))
        }
        _ => Err(bad(&format!(
            "more than one project is named {name}; pass its folder's full path"
        ))),
    }
}

/// The project whose folder is `path`, else that folder when it may
/// become a project: not the whole disk, a home folder, keys, a git
/// folder or Ovra's data, and neither in nor around the caller's project.
fn folder_target(
    core: &Core,
    own: Option<&Project>,
    others: &[Project],
    path: &str,
) -> Result<Target> {
    if path
        .chars()
        .any(|c| c.is_control() || crate::untrusted::hides_text(c))
    {
        return Err(bad("a folder is plain text"));
    }
    let path = crate::agents::grants::clean(path)?;
    let shown = path.to_string_lossy().into_owned();
    if own.is_some_and(|p| start::same_folder(&p.root, &shown)) {
        return Err(bad(
            "that folder is this task's own project; do the work here instead",
        ));
    }
    if let Some(known) = others.iter().find(|p| start::same_folder(&p.root, &shown)) {
        return Ok(Target::Project(known.clone()));
    }
    may_open(core, own, others, &path)?;
    Ok(Target::Folder(path))
}

/// Refuses a folder that may not become a project: a home folder or one
/// at the top of the disk, keys or logins, a git folder, Ovra's data, a
/// task's copy, a folder in or around a project of the person's, and a
/// worktree of a repository the person has as a project.
/// Folders compare in any case where names do (macOS and Windows).
fn may_open(core: &Core, own: Option<&Project>, others: &[Project], path: &Path) -> Result<()> {
    let names = path
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .count();
    if super::board::holds_a_home(path) || names < 2 {
        return Err(bad(
            "a home folder or one at the top of the disk is never opened as a project; name \
             the repository folder in it",
        ));
    }
    let copy = path
        .components()
        .any(|c| c.as_os_str().eq_ignore_ascii_case(".ovra-copies"));
    if copy {
        return Err(bad("that folder is a task's copy, never a project"));
    }
    if let Some(own) = own {
        let root = Path::new(&own.root);
        if within(path, root) {
            return Err(bad(
                "that folder is in this task's own project; do the work here instead",
            ));
        }
        if within(root, path) {
            return Err(bad(
                "that folder holds this task's own project; name the repository folder in it",
            ));
        }
    }
    for other in others {
        let root = Path::new(&other.root);
        if within(path, root) || within(root, path) {
            return Err(bad(&format!(
                "that folder is in or around the project {}; name that project instead",
                other.name
            )));
        }
    }
    worktree_of_listed(core, own, others, path)?;
    let root = own.map(|p| PathBuf::from(&p.root)).unwrap_or_default();
    crate::agents::grants::checked(path, false, core.data_dir(), &root)
}

/// Refuses a worktree (`git worktree add`) of a repository the person
/// already has as a project: it is that project, not one of its own, and
/// listed twice it outlives the agent that made it as a second project
/// whose folder may go any moment (`git worktree remove`).
fn worktree_of_listed(
    core: &Core,
    own: Option<&Project>,
    others: &[Project],
    path: &Path,
) -> Result<()> {
    let store = core.project_store();
    let Some(checkout) = store.checkout(path).filter(|c| c.linked) else {
        return Ok(());
    };
    let same = |p: &&Project| {
        store
            .checkout(Path::new(&p.root))
            .is_some_and(|c| c.repository == checkout.repository)
    };
    if own.as_ref().is_some_and(same) {
        return Err(bad(
            "that folder is a git worktree of this task's own project, not a project of its \
             own; do the work here instead: the task's copy is its own worktree",
        ));
    }
    if let Some(project) = others.iter().find(same) {
        return Err(bad(&format!(
            "that folder is a git worktree of the project {}, not a project of its own; \
             name {} instead: its task works in its own copy",
            project.name, project.name
        )));
    }
    Ok(())
}

/// Whether `inner` is `outer` or inside it, in any case where folders'
/// names are (macOS and Windows).
fn within(inner: &Path, outer: &Path) -> bool {
    let parts = |p: &Path| -> Vec<String> {
        p.components()
            .filter(|c| {
                matches!(
                    c,
                    std::path::Component::Normal(_) | std::path::Component::Prefix(_)
                )
            })
            .map(|c| {
                let c = c.as_os_str().to_string_lossy().into_owned();
                if cfg!(any(target_os = "macos", windows)) {
                    c.to_lowercase()
                } else {
                    c
                }
            })
            .collect()
    };
    let (inner, outer) = (parts(inner), parts(outer));
    !outer.is_empty() && inner.len() >= outer.len() && inner[..outer.len()] == outer[..]
}

/// Opens `folder` as a project, which the person allowed; `true` with it
/// when it was not one before. The store reads the folder itself (it must
/// be one): a folder whose real place is not the one asked for (a link) is
/// refused and left out of the person's list, so what the card showed and
/// what a rule names is what opens.
fn opened(core: &Core, caller: &ToolCaller, folder: &Path) -> Result<(Project, bool)> {
    let known: Vec<Project> = core.project_store().list()?;
    let project = core.add_project_for_task(folder)?;
    let added = !known.iter().any(|p| p.id == project.id);
    let refused = if project.id == caller.project {
        Some(bad(
            "that folder is this task's own project; do the work here instead",
        ))
    } else if !start::same_folder(&project.root, &folder.to_string_lossy()) {
        Some(bad(
            "that folder's real place is elsewhere (a link); pass the folder's real path",
        ))
    } else {
        let own = known.iter().find(|p| p.id == caller.project);
        let others: Vec<Project> = known
            .iter()
            .filter(|p| p.id != caller.project && p.id != project.id)
            .cloned()
            .collect();
        may_open(core, own, &others, Path::new(&project.root)).err()
    };
    if let Some(refused) = refused {
        if added {
            let _ = core.project_store().remove(&project.id);
            core.projects_changed_for_task();
        }
        return Err(refused);
    }
    Ok((project, added))
}

/// Decides the start by the caller's project's `StartTask` rules, else
/// asks the person and waits; `Ok(true)` when a rule allowed it, `Ok(false)`
/// when the person did.
async fn approved(
    core: &Core,
    caller: &ToolCaller,
    name: &str,
    root: &str,
    target: &Target,
    tool: &ToolRequest,
) -> Result<bool> {
    // An unreadable policy decides nothing: the person is asked.
    let decided = core
        .project_store()
        .policy(&caller.project)
        .ok()
        .and_then(|p| start::decide(&p, root));
    // At Bypass nothing asks but the person's deny rules (ADR 0024; owner
    // 2026-12-07 for start_task), on a remote machine only with its
    // switch; the limit below still holds.
    let bypass = core
        .sessions()
        .find(&caller.session, |s| s.info().access)
        .ok()
        .flatten()
        == Some(AccessLevel::Bypass)
        && core.allows_level(AccessLevel::Bypass)
        // Nor once its browser read a page from outside this computer.
        && !crate::browser::navigation::has_read_the_web(core, &caller.session);
    // Across the wall between groups (ADR 0038, amendment 2026-12-10) the
    // person reads what goes over on the card: no rule, nor Bypass, carries
    // one group's text into another's task.
    // A folder opened for it joins no group.
    let across = core.groups().map_or(true, |groups| match target {
        Target::Project(project) => crate::groups::apart(&groups, &caller.project, &project.id),
        Target::Folder(_) => crate::groups::group_of(&groups, &caller.project).is_some(),
    });
    let decided = match decided {
        Some((PolicyAction::Deny, _)) => decided,
        _ if across => None,
        _ if bypass => Some((
            PolicyAction::Auto,
            crate::policy::access::BYPASS_RULE.to_owned(),
        )),
        other => other,
    };
    // A task started elsewhere, and a session past its share, always ask:
    // no chain or loop of tasks runs on a rule alone.
    // A rule's start is counted at once, under the same lock as the check,
    // so calls made together cannot pass the limit; a start that fails
    // still counts.
    let rules_count = {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        let fits = !guard.started_elsewhere.contains(&caller.session)
            && guard.by_rule.get(&caller.session).copied().unwrap_or(0) < MAX_BY_RULE;
        let by_rule = matches!(decided, Some((PolicyAction::Auto, _)));
        if fits && by_rule {
            *guard.by_rule.entry(caller.session.clone()).or_default() += 1;
        }
        fits
    };
    let decided = decided.filter(|(action, _)| *action != PolicyAction::Auto || rules_count);
    let record = |allowed: bool, by: DecidedBy| {
        crate::audit::tool_decided(
            core,
            &caller.project,
            Some(&caller.session),
            tool,
            allowed,
            by,
            crate::audit::Detail::default(),
        )
    };
    match decided {
        Some((PolicyAction::Deny, rule)) => {
            let _ = record(false, DecidedBy::Policy { rule }).await;
            return Err(forbidden(format!(
                "the project's rules refuse tasks in {name}; tell the person what should change \
                 there"
            )));
        }
        Some((PolicyAction::Auto, rule)) => {
            let _ = record(true, DecidedBy::Policy { rule }).await;
            return Ok(true);
        }
        _ => {}
    }
    let host = AgentHost::new(
        caller.session.clone(),
        caller.project.clone(),
        core.sessions().clone(),
        core.sink(),
    );
    let title = match target {
        Target::Project(_) => format!("Start a task in {name}"),
        Target::Folder(_) => format!("Open {name} and start a task there"),
    };
    let root = root.to_owned();
    let always = move |_: Option<&std::path::Path>, _: Option<&_>| start::always(&root).into();
    let answer = host.ask_person(tool, Some(title), None, always).await;
    if answer.decision == Decision::Allow {
        return Ok(false);
    }
    let why = answer
        .message
        .filter(|m| !m.trim().is_empty())
        .map(|m| format!(": {m}"))
        .unwrap_or_default();
    Err(forbidden(format!(
        "the person did not allow a task in {name}{why}; nothing was started"
    )))
}

/// `access` lowered to the level the person gave `project`'s new tasks;
/// with none (the asker has no level), that level, at most Auto.
fn at_most_its_own(
    core: &Core,
    project: &ProjectId,
    access: Option<AccessLevel>,
) -> Result<Option<AccessLevel>> {
    let own = crate::policy::access::level(&core.project_store().policy(project)?);
    Ok(Some(access.unwrap_or(AccessLevel::Auto).min(own)))
}

/// A session changed state: if it is a task an agent started elsewhere
/// and its turn ended, the asking session reads its last answer once, so
/// it goes on without the person passing the result along. An asking
/// session that ended is left alone: the person stopped it, and only
/// the person starts it again.
pub(super) fn on_status(core: &Core, session: &SessionId) {
    let Some((asker, from)) = core.orchestration_state().lock().started_by.remove(session) else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (core, session) = (core.clone(), session.clone());
    runtime.spawn(async move {
        let Some(note) = report(&core, &session, &from) else {
            return;
        };
        // Never resumes it: a session that ended takes no message.
        let parts = vec![(note, MessageFrom::Ovra)];
        let _ = crate::agents::send(&core.agents_ctx(), asker, parts);
    });
}

/// Ovra's note to the asking session: how the task in `project` ended and
/// its agent's last answer, as that agent's words.
fn report(core: &Core, session: &SessionId, project: &str) -> Option<String> {
    let (status, transcript) = core
        .sessions()
        .find(session, |s| (s.status().clone(), s.transcript()))
        .ok()?;
    let last = transcript
        .iter()
        .rev()
        .find_map(|m| match m {
            AgentMessage::AssistantText {
                text, parent: None, ..
            } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
        .unwrap_or("(no answer)");
    let mut cut = last.len().min(MAX_REPORT);
    while !last.is_char_boundary(cut) {
        cut -= 1;
    }
    let more = if cut < last.len() {
        "\n(cut short)"
    } else {
        ""
    };
    let how = match status {
        AgentStatus::Failed { .. } => "failed",
        AgentStatus::Stopped => "was stopped",
        _ => "finished its turn",
    };
    Some(format!(
        "Ovra: the task you started in {project} {how}; the person reviews its changes there. \
         Its agent's last answer:\n{}{more}",
        crate::untrusted::untrusted("answer", &last[..cut])
    ))
}

#[cfg(test)]
mod tests;
