//! Conversations from a terminal (`docs/specs/terminal-sessions.md`): the
//! person's own Claude conversations in a project's main checkout, which
//! Ovra can take in as a stopped task, and a task's conversation continued
//! in a terminal. Only ids and names are read, never the login (ADR 0006).

use std::collections::HashSet;
use std::path::PathBuf;

use super::requests::{Asked, Ctx, conflict, prepare, task_title};
use super::{Launch, lock, now_ms};
use crate::protocol::agents::{
    AgentKind, AgentMessage, AgentStatus, MessageFrom, SessionId, SessionInfo, SessionMode,
    TERMINAL_CONVERSATIONS_LIMIT, TerminalConversation, TurnUsage,
};
use crate::protocol::projects::ProjectId;
use crate::protocol::terminals::{TermSize, TerminalId};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::ResumeCommand;

type Result<T> = std::result::Result<T, ProtocolError>;

/// The first line of a task taken in, in Ovra's words: what was said in the
/// terminal stays there.
pub(super) const TAKEN_NOTE: &str =
    "Started in a terminal: its earlier messages show there. Write what to do next.";

/// `agents.from_terminal`: the conversations of the project's account in
/// its main checkout that no kept session of Ovra's has.
pub(super) async fn list(ctx: &Ctx<'_>, project: &ProjectId) -> Result<Vec<TerminalConversation>> {
    let root = PathBuf::from(ctx.projects.get(project)?.root);
    let settings = ctx.projects.agent_settings()?;
    let account = super::accounts::choose(&settings, project, None)?;
    let known = known(ctx, project);
    let found = ctx
        .runtime
        .conversations(
            AgentKind::Claude,
            root,
            account.config_dir.map(PathBuf::from),
            TERMINAL_CONVERSATIONS_LIMIT + known.len(),
        )
        .await;
    Ok(found
        .into_iter()
        .filter(|c| !known.contains(&c.id))
        .take(TERMINAL_CONVERSATIONS_LIMIT)
        .collect())
}

/// The agents' own ids of `project`'s kept sessions.
fn known(ctx: &Ctx<'_>, project: &ProjectId) -> HashSet<String> {
    lock(&ctx.sessions.list)
        .iter()
        .filter(|s| &s.info.project == project)
        .filter_map(|s| s.agent_session.clone())
        .collect()
}

/// `agents.take_from_terminal`: a stopped direct task whose agent
/// conversation is `id`, which only a listed conversation can be; the task
/// that took it already answers again.
pub(super) async fn take(ctx: &Ctx<'_>, project: &ProjectId, id: &str) -> Result<SessionInfo> {
    // One take at a time, so a conversation becomes one task.
    let _taking = ctx.sessions.taking.lock().await;
    let taken = lock(&ctx.sessions.list)
        .iter()
        .find(|s| &s.info.project == project && s.agent_session.as_deref() == Some(id))
        .map(super::Session::info);
    if let Some(info) = taken {
        return Ok(info);
    }
    let conversation = list(ctx, project)
        .await?
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::NotFound,
                "this terminal conversation is gone or was never in this project",
            )
        })?;
    let target = ctx.projects.get(project)?;
    let settings = ctx.projects.agent_settings()?;
    let account = super::accounts::choose(&settings, project, None)?;
    // The project's level for new tasks, as `agents.start` takes it.
    let access = crate::policy::access::level(&ctx.projects.policy(project)?);
    let access = match crate::policy::access::check(ctx.sessions.core().as_ref(), access) {
        Ok(()) => access,
        Err(_) => access.min(crate::protocol::policy::AccessLevel::WorkAlone),
    };
    let session = ctx.sessions.next_id();
    let now = now_ms();
    let info = SessionInfo {
        id: session.clone(),
        project: project.clone(),
        agent: AgentKind::Claude,
        mode: SessionMode::Direct,
        status: AgentStatus::Stopped,
        title: task_title(&conversation.title),
        // Its name came with it: Ovra does not ask the agent for another.
        named: true,
        kind: None,
        kind_chosen: false,
        usage: TurnUsage::default(),
        resumable: false,
        billing: None,
        sandbox: None,
        sandbox_reported: false,
        account: account.id,
        undone_from: None,
        can_undo_go_back: false,
        no_web: false,
        model: None,
        effort: None,
        context_size: Default::default(),
        pick: None,
        started_ms: Some(now),
        active_ms: Some(now),
        status_since_ms: Some(now),
        planning: false,
        queue: Vec::new(),
        interrupted: false,
        turn_stopped: false,
        idle_at_quit: false,
        terminal: false,
        stuck: None,
        schedule: None,
        activity: None,
        access: Some(access),
        background: Vec::new(),
        grants: Vec::new(),
        agreed: Vec::new(),
        plan_wait_ms: None,
        wait_retry: false,
    };
    let launch = Launch {
        cwd: PathBuf::from(target.root),
        tools: None,
    };
    ctx.sessions.insert(info, launch, None, Vec::new());
    ctx.sessions.find(&session, |s| {
        s.set_agent_session(conversation.id);
        s.push(AgentMessage::UserText {
            text: TAKEN_NOTE.to_owned(),
            from: MessageFrom::Ovra,
        });
        s.save();
        s.info()
    })
}

/// `agents.continue_in_terminal`: the agent's own command for the session's
/// conversation, in a terminal in its folder. The project's agent settings
/// load there only as they would for the session itself.
pub(super) async fn continue_in_terminal(
    ctx: &Ctx<'_>,
    session: &SessionId,
    size: TermSize,
) -> Result<TerminalId> {
    let (info, conversation, launch) = ctx
        .sessions
        .find(session, |s| (s.info(), s.agent_session(), s.launch()))?;
    if !info.status.is_ended() {
        return Err(conflict(
            "the task is still running here; stop it before you continue it in a terminal",
        ));
    }
    let conversation =
        conversation.ok_or_else(|| conflict("the agent did not say how to continue this task"))?;
    // Only a direct task worked in the main checkout, where one whose folder
    // is not known since a restart would go on.
    if info.mode != SessionMode::Direct && launch.is_none() {
        return Err(conflict(
            "this task's folder is not known since Ovra restarted",
        ));
    }
    let root = PathBuf::from(ctx.projects.get(&info.project)?.root);
    let cwd = launch
        .as_ref()
        .map_or_else(|| root.clone(), |l| l.cwd.clone());
    // `claude` in the terminal writes where it runs: in the main checkout it
    // waits for no other writer, whatever the task was (research, a lead).
    let (mode, tools) = if cwd == root {
        (SessionMode::Direct, None)
    } else {
        (info.mode, launch.as_ref().and_then(|l| l.tools))
    };
    let target = prepare(
        ctx,
        Some(session),
        &info.project,
        Asked {
            agent: info.agent,
            mode,
            tools,
            account: info.account.as_deref(),
            review_of_worker: false,
        },
    )
    .await?;
    // Only in the main checkout of a project the person trusts, unchanged
    // since: a copy an agent wrote never loads its own settings and servers
    // there unsandboxed.
    let trusted = target.trusted && cwd == root;
    let command = ctx
        .runtime
        .resume_command(ResumeCommand {
            agent: info.agent,
            id: conversation,
            cwd,
            executable: target.account.executable.map(PathBuf::from),
            config_dir: target.account.config_dir.map(PathBuf::from),
            trusted,
        })
        .await?;
    ctx.terminals.open_command(command, size, ctx.sink.clone())
}
