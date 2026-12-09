//! Side questions (`docs/specs/side-questions.md`): the person asks about a
//! running task and the agent answers from its conversation so far, in a
//! branch that only reads and that the session never sees, while its turn
//! goes on.
//! Nothing of it is kept.

use std::sync::Arc;

use super::requests::Ctx;
use super::{Sessions, check_text};
use crate::protocol::agents::SessionId;
use crate::protocol::policy::{AccessLevel, Policy, PolicyAction};
use crate::protocol::{ErrorCode, ProtocolError};

type Result<T> = std::result::Result<T, ProtocolError>;

/// Answers `question` about `session`'s task.
pub(crate) async fn ask(ctx: &Ctx<'_>, session: &SessionId, question: String) -> Result<String> {
    check_text(&question)?;
    let (outside, project, agent, alive, spec, conversation) = ctx.sessions.find(session, |s| {
        (
            s.info().access.is_some_and(AccessLevel::outside_sandbox) || s.relaunch().ran_outside(),
            s.info().project,
            s.info().agent,
            (s.process().is_some() || s.sleeps()) && !s.stopping() && !s.status().is_ended(),
            s.spec(),
            s.agent_session(),
        )
    })?;
    let branches = super::terminal::providers(ctx.runtime, ctx.projects)
        .iter()
        .any(|p| p.id == agent && p.capabilities.fork);
    if !branches {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this agent cannot answer side questions",
        ));
    }
    if spec.as_ref().is_some_and(|s| s.terminal) {
        // A side question runs `claude -p`, the very path a terminal start
        // is there to avoid.
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this session runs in a terminal: ask on its screen",
        ));
    }
    let (true, Some(mut spec), Some(conversation)) = (alive, spec, conversation) else {
        return Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the task is not running; send a message instead",
        ));
    };
    let answering = Answering::begin(ctx.sessions, session)?;
    spec.prompt = question;
    spec.resume = Some(conversation);
    // Only the conversation and reading the work dir: no IDE tools, no
    // servers, nothing to write.
    spec.tools = None;
    spec.servers.clear();
    spec.images.clear();
    spec.add_dirs.clear();
    spec.sandbox.work_dir_read_only = true;
    spec.sandbox.write.clear();
    spec.sandbox.more_work_dirs.clear();
    spec.sandbox.forward.clear();
    spec.sandbox.expose.clear();
    // It stays in the session's sandbox, whatever the session's level
    // (ADR 0019): the run's spec has `outside_sandbox` off already.
    spec.outside_sandbox = false;
    // Its reads never reach Ovra (`-p` with no hook): where a project rule
    // asks about or refuses a read, it reads nothing; nor where the
    // session ran as the person, whose reads Ovra's "Always asks" list
    // decides and where this computer may have no sandbox to hold it. The
    // runtime takes a policy here as that sign; an unreadable one holds too.
    let policy = ctx.projects.policy(&project);
    spec.policy = match policy {
        Ok(policy) if !outside && !holds_reads(&policy) => None,
        Ok(policy) => Some(policy),
        Err(_) => Some(Policy::default()),
    };
    // Dropping the runtime's future ends its process.
    tokio::select! {
        answer = ctx.runtime.aside(spec) => answer,
        () = answering.stop.notified() => Err(ProtocolError::new(
            ErrorCode::Conflict,
            "the task was stopped before the agent answered",
        )),
    }
}

/// Whether a deny or ask rule covers a tool that reads files.
fn holds_reads(policy: &Policy) -> bool {
    const READS: [&str; 5] = ["Read", "Grep", "Glob", "NotebookRead", "LS"];
    policy
        .rules
        .iter()
        .any(|r| r.action != PolicyAction::Auto && READS.contains(&r.tool.as_str()))
}

/// One side question at a time per session, until dropped.
struct Answering {
    sessions: Arc<Sessions>,
    session: SessionId,
    /// Woken when the session stops.
    stop: Arc<tokio::sync::Notify>,
}

impl Answering {
    fn begin(sessions: &Arc<Sessions>, session: &SessionId) -> Result<Self> {
        let Some(stop) = sessions.find(session, |s| s.begin_aside())? else {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the agent is already answering a side question in this task",
            ));
        };
        Ok(Self {
            sessions: sessions.clone(),
            session: session.clone(),
            stop,
        })
    }
}

impl Drop for Answering {
    fn drop(&mut self) {
        let _ = self.sessions.find(&self.session, |s| s.end_aside());
    }
}
