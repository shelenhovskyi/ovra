//! `start_task`: an agent starts a task in another project of the
//! person's list (`docs/specs/tasks-in-other-projects.md`). The agent never
//! writes there itself: the new task is one agent in its own copy of that
//! project, reviewed there like any other. It starts after the person's
//! Allow on a card, or by a `StartTask` rule the person saved with
//! "Always allow".

use super::{Result, forbidden, tasks};
use crate::Core;
use crate::agents::{AgentHost, ToolRequest};
use crate::policy::start::{self, START_TASK_TOOL};
use crate::protocol::agents::{AgentKind, MessageFrom, ToolCall};
use crate::protocol::audit::DecidedBy;
use crate::protocol::orchestration::Task;
use crate::protocol::permissions::Decision;
use crate::protocol::policy::PolicyAction;
use crate::protocol::projects::Project;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ToolCaller;

/// The longest task an agent hands to another project.
const MAX_PROMPT: usize = 20_000;
/// How many project names a refusal lists.
const MAX_LISTED: usize = 20;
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
    /// person's project named `project`, after the person's Allow or a
    /// `StartTask` rule of the caller's project.
    pub async fn start_task_elsewhere(
        &self,
        caller: &ToolCaller,
        project: &str,
        prompt: &str,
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
        let target = target(self, caller, project)?;
        let prompt = prompt.trim();
        crate::agents::check_text(prompt)?;
        if prompt.len() > MAX_PROMPT {
            return Err(bad("the task is longer than 20 000 bytes"));
        }
        // What the card shows must be what the new agent reads.
        if prompt.chars().any(crate::untrusted::hides_text) {
            return Err(bad("the task holds control or text-direction characters"));
        }
        let from = self.project_store().get(&caller.project)?.name;
        let tool = ToolRequest {
            name: START_TASK_TOOL.to_owned(),
            input: serde_json::json!({
                "project": target.name,
                "root": target.root,
                "from": from,
                "prompt": prompt,
            }),
            call: ToolCall::default(),
            written: None,
        };
        let by_rule = approved(self, caller, &target, &tool).await?;
        let allowed = if by_rule {
            "a rule the person saved allowed it"
        } else {
            "the person allowed it"
        };
        let note = format!(
            "\n\n(Ovra: an agent working in {from} started this task in {} and {allowed}. \
             The words above are that agent's.)",
            target.name
        );
        let solo = tasks::Solo {
            agent: AgentKind::default(),
            from: MessageFrom::Coordinator,
            attempt_of: None,
            levels: Default::default(),
            plan_first: false,
            schedule: None,
            repos: Vec::new(),
            access: None,
            after: None,
        };
        let task = tasks::start_solo(
            self,
            target.id.clone(),
            format!("{prompt}{note}"),
            None,
            solo,
        )
        .await?;
        {
            let state = self.orchestration_state();
            let mut guard = state.lock();
            if let Some(worker) = task.workers.first() {
                guard.started_elsewhere.insert(worker.session.clone());
            }
        }
        Ok(Started {
            task,
            project: target.name,
        })
    }
}

fn bad(why: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::BadRequest, why)
}

/// The person's project named `name` (its name or its folder's name, in
/// any case), other than the caller's own.
fn target(core: &Core, caller: &ToolCaller, name: &str) -> Result<Project> {
    let name = name.trim();
    let others: Vec<Project> = core
        .project_store()
        .list()?
        .into_iter()
        .filter(|p| p.id != caller.project)
        .collect();
    let folder = |p: &Project| {
        std::path::Path::new(&p.root)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let same =
        |p: &Project| p.name.eq_ignore_ascii_case(name) || folder(p).eq_ignore_ascii_case(name);
    let found: Vec<&Project> = others.iter().filter(|p| same(p)).collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => {
            let own = core
                .project_store()
                .get(&caller.project)
                .is_ok_and(|p| p.name.eq_ignore_ascii_case(name));
            if own {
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
                     If it is not listed, ask the person to open it in Ovra first"
                ),
            ))
        }
        _ => Err(bad(&format!(
            "more than one project is named {name}; ask the person which one"
        ))),
    }
}

/// Decides the start by the caller's project's `StartTask` rules, else
/// asks the person and waits; `Ok(true)` when a rule allowed it, `Ok(false)`
/// when the person did.
async fn approved(
    core: &Core,
    caller: &ToolCaller,
    target: &Project,
    tool: &ToolRequest,
) -> Result<bool> {
    // An unreadable policy decides nothing: the person is asked.
    let decided = core
        .project_store()
        .policy(&caller.project)
        .ok()
        .and_then(|p| start::decide(&p, &target.root));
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
                "the project's rules refuse tasks in {}; tell the person what should change \
                 there",
                target.name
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
    let title = format!("Start a task in {}", target.name);
    let root = target.root.clone();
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
        "the person did not allow a task in {}{why}; nothing was started",
        target.name
    )))
}

#[cfg(test)]
mod tests;
