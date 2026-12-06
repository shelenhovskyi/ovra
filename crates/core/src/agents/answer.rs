//! The Coordinator's own answer to the person (`docs/specs/coordinator-
//! answers.md`): one `claude -p` in the project's main checkout that only
//! reads (`Read`, `Grep`, `Glob`), in a read-only sandbox whose network
//! reaches Claude's own hosts alone. No session, nothing kept.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use super::net::NetOnce;
use super::requests::{Ctx, profile};
use crate::protocol::agents::{AgentKind, SessionId, SessionMode};
use crate::protocol::levels::Level;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::AgentSpec;

type Result<T> = std::result::Result<T, ProtocolError>;

/// Numbers each answer's proxy, which is keyed like a session's.
static MADE: AtomicU64 = AtomicU64::new(0);

/// Asks `prompt` of Claude with `account` (`None`: the project's), reading
/// only; `partial` hears the answer's text as it is written.
/// Refused where Claude runs in a terminal: `-p` is what that avoids.
pub(crate) async fn ask(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    account: Option<&str>,
    prompt: String,
    level: Level,
    partial: crate::services::Partial,
) -> Result<String> {
    let (spec, _proxy) =
        once_spec(ctx, "coordinator-answer", project, account, prompt, level).await?;
    ctx.runtime.answer_streaming(spec, partial).await
}

/// [`ask`] in the project Coordinator's kept conversation (ADR 0028): goes
/// on with `resume` when set, else starts one. The same read-only sandbox
/// and tools; only the conversation is kept.
pub(crate) async fn converse(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    account: Option<&str>,
    prompt: String,
    level: Level,
    partial: crate::services::Partial,
    resume: Option<String>,
) -> Result<crate::services::Conversed> {
    let (mut spec, _proxy) =
        once_spec(ctx, "coordinator-answer", project, account, prompt, level).await?;
    spec.resume = resume;
    ctx.runtime.converse(spec, partial).await
}

/// Asks the kept conversation `conversation` once in a branch that is not
/// kept, with no tools: the Coordinator's handoff before a new one.
pub(crate) async fn branch(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    account: Option<&str>,
    conversation: String,
    prompt: String,
) -> Result<String> {
    let (mut spec, _proxy) = once_spec(
        ctx,
        "coordinator-handoff",
        project,
        account,
        prompt,
        Level::default(),
    )
    .await?;
    spec.resume = Some(conversation);
    ctx.runtime.aside(spec).await
}

/// The spec of one answer that is not kept, its id named after `kind`: in
/// the project's main checkout, in a read-only sandbox whose network
/// reaches Claude's own hosts alone, with the project's hooks off. The
/// proxy lives as long as the [`NetOnce`] does.
pub(super) async fn once_spec(
    ctx: &Ctx<'_>,
    kind: &str,
    project: &ProjectId,
    account: Option<&str>,
    prompt: String,
    level: Level,
) -> Result<(AgentSpec, NetOnce)> {
    let found = ctx.projects.get(project)?;
    let settings = ctx.projects.agent_settings()?;
    if super::terminal::starts_in(ctx.runtime, &settings, AgentKind::Claude) {
        return Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "Claude runs in a terminal",
        ));
    }
    let account = super::accounts::choose(&settings, project, account)?;
    let id = SessionId(format!(
        "{kind}-{}",
        MADE.fetch_add(1, Ordering::Relaxed) + 1
    ));
    let (network, proxy) = ctx
        .sessions
        .net_once(project, &id, ctx.sink.clone())
        .await?;
    let root = PathBuf::from(&found.root);
    let sandbox = profile(&found, SessionMode::Research, &root, network, Vec::new());
    let spec = AgentSpec {
        session: id,
        agent: AgentKind::Claude,
        mode: SessionMode::Research,
        cwd: root,
        add_dirs: Vec::new(),
        prompt,
        executable: account.executable.map(PathBuf::from),
        config_dir: account.config_dir.map(PathBuf::from),
        tools: None,
        // Only the person's own settings: the project's hooks never run.
        trusted: false,
        resume: None,
        sandbox,
        outside_sandbox: false,
        contain_commands: false,
        auto_mode: false,
        no_web: true,
        level,
        images: Vec::new(),
        servers: Vec::new(),
        plugins: Default::default(),
        terminal: false,
        policy: None,
        // Only answers: today's allowlist, no keys.
        person_env: crate::services::PersonEnv {
            hidden: true,
            keys: Vec::new(),
        },
        helpers: Default::default(),
    };
    Ok((spec, proxy))
}
