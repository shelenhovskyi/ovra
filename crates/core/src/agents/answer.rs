//! The Coordinator's own answer to the person (`docs/specs/coordinator-
//! answers.md`): one `claude -p` in the project's main checkout that only
//! reads (`Read`, `Grep`, `Glob`), in a read-only sandbox whose network
//! reaches Claude's own hosts alone. No session, nothing kept. Where a task
//! would run as Auto, the kept turn acts instead (`docs/specs/coordinator-acts.md`).

use std::path::{Path, PathBuf};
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

/// The answer of the Coordinator over several projects (ADR 0038): as
/// [`ask`], in `project`'s folder, and reading the other projects'
/// folders `also` too, still read only; never `walled`, when given, in
/// place of the wall `project`'s side has (Home's own), and in `cwd`, when
/// given, in place of `project`'s folder, at `level`, with the web when
/// `web`. Not streamed.
pub(crate) async fn over(
    ctx: &Ctx<'_>,
    project: &ProjectId,
    also: Vec<PathBuf>,
    (cwd, walled): (Option<PathBuf>, Option<Vec<PathBuf>>),
    account: Option<&str>,
    prompt: String,
    (level, web): (Level, bool),
) -> Result<String> {
    let (mut spec, _proxy) =
        once_spec(ctx, "coordinator-over", project, account, prompt, level).await?;
    // `WebSearch` and `WebFetch`, as ADR 0013 gives a research session:
    // through its own proxy where a sandbox runs.
    spec.no_web = !web;
    spec.sandbox.read.extend(also.iter().cloned());
    spec.add_dirs.extend(also);
    match walled {
        // Home's own wall: nothing behind it stays readable, a folder
        // Claude's settings add included, and Claude never reads there:
        // Home answers without a hook, so its own rules are the guard.
        Some(walled) => {
            // The first project's own wall made its folders readable:
            // never Home's, whose wall is its own.
            let theirs = std::mem::take(&mut spec.walled);
            spec.sandbox.read.retain(|dir| !theirs.contains(dir));
            for list in [&mut spec.sandbox.read, &mut spec.add_dirs] {
                list.retain(|dir| {
                    !walled
                        .iter()
                        .any(|root| super::claude_dirs::crosses(root, dir))
                });
            }
            spec.hidden = walled;
        }
        // A group's: a walled folder that holds one it reads is the
        // sandbox's to keep.
        None => spec.walled.retain(|root| {
            !spec
                .add_dirs
                .iter()
                .any(|dir| crate::policy::inside(root, dir).is_some())
        }),
    }
    // Home over groups alone: its own empty folder, not a group's.
    if let Some(cwd) = cwd {
        // Nor that project's attachments: only what `also` names.
        spec.sandbox.read.clone_from(&spec.add_dirs);
        spec.sandbox.work_dir.clone_from(&cwd);
        spec.cwd = cwd;
    }
    ctx.runtime.answer_streaming(spec, Box::new(|_| {})).await
}

/// [`ask`] in the project Coordinator's kept conversation (ADR 0028): goes
/// on with `resume` when set, else starts one. The same read-only sandbox
/// and tools, unless it `acts` (`docs/specs/coordinator-acts.md`): then it
/// works in the project's folder as the person's own Claude Code does in
/// auto mode, outside the sandbox, with the person's environment (no keys)
/// and the MCP servers a task there would get.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn converse(
    ctx: &Ctx<'_>,
    core: Option<&crate::Core>,
    project: &ProjectId,
    account: Option<&str>,
    prompt: String,
    level: Level,
    partial: crate::services::Partial,
    resume: Option<String>,
    acts: bool,
) -> Result<crate::services::Conversed> {
    let (mut spec, _proxy) =
        once_spec(ctx, "coordinator-answer", project, account, prompt, level).await?;
    spec.resume = resume;
    if acts {
        spec.mode = SessionMode::Direct;
        spec.outside_sandbox = true;
        spec.auto_mode = true;
        spec.no_web = false;
        // The keys a long run's commands keep are a task session's; the
        // Coordinator's turn keeps none of its own.
        spec.person_env = super::requests::person_env(ctx, None, project, AgentKind::Claude, true)
            .await
            .0;
        if let Some(core) = core {
            let mut servers = crate::catalog::servers::for_session(core, project).await;
            let own = crate::catalog::servers::own_for_session(
                core,
                project,
                spec.config_dir.clone(),
                &servers,
            )
            .await;
            servers.extend(own);
            spec.servers = servers;
        }
    }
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
    let mut sandbox = profile(&found, SessionMode::Research, &root, network, Vec::new());
    // The person's attachments a message names (`docs/specs/attachments.md`).
    sandbox.read.extend(
        ctx.sessions
            .core()
            .and_then(|core| crate::context::attachments::readable(&core, project)),
    );
    // The folders the person's Claude settings add to the project, read
    // as the project is (`docs/specs/claude-folders.md`): the project's own
    // settings count once the person trusts them, as for its tasks.
    let added = match ctx.sessions.core() {
        Some(core) => {
            let trusted = found.trusted
                && super::requests::review(ctx, project)
                    .await
                    .is_ok_and(|r| r.applies());
            let (account_dir, home) = super::claude_dirs::account_and_home(
                ctx.runtime,
                account.config_dir.clone().map(PathBuf::from),
            );
            super::claude_dirs::of_project(&core, account_dir, home.as_deref(), &root, trusted)
                .await
        }
        None => Vec::new(),
    };
    // The wall between groups (ADR 0038, amendment 2026-12-10).
    let mut walled: Vec<PathBuf> =
        crate::groups::walled_for(ctx.projects, project, &[Path::new(&found.root)], &[])
            .into_iter()
            .map(PathBuf::from)
            .collect();
    let claude_dirs = super::claude_dirs::through_wall(&added, &mut walled);
    sandbox.read.extend(claude_dirs.iter().cloned());
    // Other groups' projects are read, never changed (ADR 0038, amendment
    // 2026-12-11).
    sandbox.read.extend(walled.iter().cloned());
    let spec = AgentSpec {
        session: id,
        agent: AgentKind::Claude,
        mode: SessionMode::Research,
        cwd: root,
        add_dirs: claude_dirs,
        allowed_tools: Vec::new(),
        walled,
        hidden: Vec::new(),
        prompt,
        executable: account.executable.map(PathBuf::from),
        config_dir: account.config_dir.map(PathBuf::from),
        tools: None,
        // Only the person's own settings: the project's hooks never run.
        trusted: false,
        resume: None,
        resume_at: None,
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
