//! Runs sessions of agents that speak ACP (Agent Client Protocol) v1 over
//! stdio: one generic adapter, with each agent described by data (ADR 0011,
//! `docs/specs/acp-adapter.md`). Every agent runs inside the sandbox; on a
//! Mac without one, only in its own copy or reading, in its own asking mode
//! (`docs/specs/auto-level.md`, defaults 5 and 6).
//! Contract: `ovra_core::services::AgentRuntime`; fake:
//! `ovra_core::fakes::ScriptedAgent`.

mod agents;
#[cfg(unix)]
mod bridge;
mod driver;
mod plugins;
mod project;
mod tools;
mod v1;

pub use agents::{Known, Research, codex, gemini, known};
#[cfg(unix)]
pub use bridge::mcp_bridge_if_asked;

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use ovra_core::no_prompts::NO_PROMPTS_ENV;
use ovra_core::protocol::agents::{
    AgentKind, AgentSetup, AgentStatus, ProjectAgentConfig, ProviderInfo, SandboxNetwork,
    SandboxReport, SessionMode, SetupState,
};
use ovra_core::protocol::catalog::Plugin;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    AgentHost, AgentRuntime, AgentSpec, AgentState, BoxFuture, CommandLine, ProfileNetwork,
    ProviderLists, Result, RunningAgent, Sandbox, SandboxProfile, SandboxStatus,
};
use tokio::io::{AsyncRead, AsyncReadExt, BufReader};
use tokio::process::Command as Process;
use tokio::sync::mpsc;

use crate::driver::{Command, Ended, STOP_GRACE};

/// Whether agents may run without a sandbox where there is none: on macOS
/// with its sandbox off (`docs/specs/auto-level.md`, defaults 5 and 6).
/// Elsewhere Claude's login is a plain file another agent could read.
const UNSANDBOXED: bool = cfg!(target_os = "macos");

/// How much of the process's stderr a failure message keeps.
const STDERR_TAIL: usize = 2000;

/// One agent that speaks ACP, described by data.
#[derive(Debug, Clone)]
pub struct AcpAgent {
    pub info: ProviderInfo,
    /// Its program, unless the person chose one: a path, or a name found
    /// on `PATH`.
    pub program: PathBuf,
    /// The arguments that make it speak ACP on stdio, such as `--acp`.
    pub args: Vec<OsString>,
    /// Its own state and the variables it needs, for its sandbox.
    pub lists: &'static ProviderLists,
    /// How Ovra checks it and tells its sign-in, for an agent Ovra knows.
    pub known: Option<Known>,
}

/// Starts sessions of the ACP agents it describes.
#[derive(Debug)]
pub struct AcpAgents {
    agents: Vec<AcpAgent>,
    /// Wraps every session's process; without one no session starts.
    sandbox: Arc<dyn Sandbox>,
    /// The agents whose last session found no sign-in, until one starts.
    signed_out: Arc<Mutex<BTreeSet<AgentKind>>>,
    /// The program an agent starts as its MCP bridge; `None` for Ovra's own.
    bridge: Option<PathBuf>,
}

impl AcpAgents {
    pub fn new(agents: Vec<AcpAgent>, sandbox: Arc<dyn Sandbox>) -> Self {
        Self {
            agents,
            sandbox,
            signed_out: Arc::default(),
            bridge: None,
        }
    }

    /// Has agents start `program` as their MCP bridge instead of Ovra's own
    /// program (for tests, whose own program is the test).
    #[cfg(feature = "fake-acp")]
    #[must_use]
    pub fn with_bridge(mut self, program: PathBuf) -> Self {
        self.bridge = Some(program);
        self
    }

    fn agent(&self, id: AgentKind) -> Option<&AcpAgent> {
        self.agents.iter().find(|a| a.info.id == id)
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AgentRuntime for AcpAgents {
    /// The agents it describes. None has an enforced policy, whatever its
    /// descriptor says: ACP has no hook that holds in an agent's auto
    /// modes, so the agent alone decides when to ask (ADR 0011). Where
    /// agents run without a sandbox ([`UNSANDBOXED`]), one works in the
    /// project's folder once the project's switch lets it.
    fn providers(&self) -> Vec<ProviderInfo> {
        let folder =
            UNSANDBOXED && matches!(self.sandbox.status(), SandboxStatus::Unavailable { .. });
        self.agents
            .iter()
            .map(|a| {
                let mut info = a.info.clone();
                info.capabilities.enforced_policy = false;
                info.capabilities.folder_when_allowed = folder;
                info
            })
            .collect()
    }

    /// Gemini's extensions and Codex's plugins, from their folders under
    /// the home folder (or `GEMINI_CLI_HOME`, `CODEX_HOME`).
    fn plugins(&self, _: Option<PathBuf>) -> BoxFuture<'_, Vec<Plugin>> {
        let kinds: Vec<AgentKind> = self.agents.iter().map(|a| a.info.id).collect();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
                let home = var(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
                let mut found = Vec::new();
                if kinds.contains(&AgentKind::Gemini)
                    && let Some(home) = var("GEMINI_CLI_HOME").or_else(|| home.clone())
                {
                    found.extend(plugins::gemini(&home));
                }
                if kinds.contains(&AgentKind::Codex)
                    && let Some(dir) = var("CODEX_HOME").or_else(|| home.map(|h| h.join(".codex")))
                {
                    found.extend(plugins::codex(&dir));
                }
                found
            })
            .await
            .unwrap_or_default()
        })
    }

    /// The project's own settings of every agent it describes, which load
    /// once the person trusts the project.
    fn project_config(&self, root: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        let mut folders: Vec<&'static str> = self
            .agents
            .iter()
            .filter_map(|a| a.known)
            .flat_map(|k| k.project_settings.iter().copied())
            .collect();
        folders.sort_unstable();
        folders.dedup();
        Box::pin(async move {
            tokio::task::spawn_blocking(move || project::inspect(&root, &folders))
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))
        })
    }

    /// Runs the program with its check arguments, outside the sandbox
    /// (as `claude --version` runs): found, broken or ready, or signed out
    /// when its last session said so.
    fn setup(
        &self,
        agent: AgentKind,
        path: Option<PathBuf>,
        _config_dir: Option<PathBuf>,
    ) -> BoxFuture<'_, AgentSetup> {
        let described = self.agent(agent).cloned();
        let signed_out = lock(&self.signed_out).contains(&agent);
        let unsandboxed = match self.sandbox.status() {
            SandboxStatus::Unavailable { reason } if !UNSANDBOXED => Some(reason),
            _ => None,
        };
        Box::pin(async move {
            let shown = path.as_ref().map(|p| p.to_string_lossy().into_owned());
            let Some(agent) = described else {
                return setup_of(shown, None, None, SetupState::NotFound);
            };
            let Some(program) = find(&path.unwrap_or_else(|| agent.program.clone()), PATH()) else {
                return setup_of(shown, None, None, SetupState::NotFound);
            };
            let check = agent.known.map_or(&["--version"][..], |k| k.check);
            let run = Process::new(&program)
                .args(check)
                .envs(
                    ovra_core::child_path::env(&[])
                        .into_iter()
                        .filter_map(|(k, v)| v.map(|v| (k, v))),
                )
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output();
            let executable = Some(program.to_string_lossy().into_owned());
            match tokio::time::timeout(CHECK_TIMEOUT, run).await {
                Err(_) => setup_of(
                    shown,
                    executable,
                    None,
                    SetupState::Broken {
                        message: format!("{} did not answer within 10 seconds", agent.info.name),
                    },
                ),
                Ok(Err(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                    setup_of(shown, None, None, SetupState::NotFound)
                }
                Ok(Err(e)) => setup_of(
                    shown,
                    executable,
                    None,
                    SetupState::Broken {
                        message: format!("could not run {}: {e}", program.display()),
                    },
                ),
                Ok(Ok(out)) if !out.status.success() => setup_of(
                    shown,
                    executable,
                    None,
                    SetupState::Broken {
                        message: format!("{} exited with {}", program.display(), out.status),
                    },
                ),
                Ok(Ok(out)) => {
                    let version = version(&String::from_utf8_lossy(&out.stdout));
                    // Installed, but it runs only inside the sandbox here.
                    let state = if let Some(reason) = unsandboxed {
                        SetupState::Broken {
                            message: format!(
                                "{} runs only inside the sandbox, which is not available here: {reason}",
                                agent.info.name
                            ),
                        }
                    } else if signed_out {
                        SetupState::SignedOut
                    } else {
                        SetupState::Ready
                    };
                    setup_of(shown, executable, version, state)
                }
            }
        })
    }

    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>> {
        let Some(agent) = self.agent(spec.agent).cloned() else {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!("no agent {:?} speaks ACP here", spec.agent),
            ));
        };
        let unsandboxed =
            UNSANDBOXED && matches!(self.sandbox.status(), SandboxStatus::Unavailable { .. });
        if let Some(what) = unsupported(&agent, &spec, unsandboxed) {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!("{} over ACP cannot {what} yet", agent.info.name),
            ));
        }
        if let Some(folder) = untrusted_refused(&agent, &spec) {
            let name = &agent.info.name;
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                format!(
                    "{name} would load the project's own settings in {}, which you have not \
                     trusted (or which changed since). Review and trust the project to run \
                     {name} here.",
                    folder.display()
                ),
            ));
        }
        if tokio::runtime::Handle::try_current().is_err() {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                "agent sessions need a Tokio runtime",
            ));
        }
        let (commands, rx) = mpsc::unbounded_channel();
        let sandbox = self.sandbox.clone();
        let reporter = host.clone();
        let signed_out = self.signed_out.clone();
        let id = agent.info.id;
        let known = agent.known;
        let name = agent.info.name.clone();
        let bridge = self.bridge.clone();
        tokio::spawn(async move {
            let status =
                guarded(async move { session(agent, &*sandbox, spec, host, rx, bridge).await });
            let status = match (status.await, known) {
                (AgentStatus::Failed { message }, Some(known)) => {
                    match agents::signed_out(&known, &message) {
                        Some(hint) => {
                            lock(&signed_out).insert(id);
                            AgentStatus::Failed {
                                message: format!("{name} is not signed in. {hint}"),
                            }
                        }
                        None => AgentStatus::Failed { message },
                    }
                }
                (status, _) => {
                    lock(&signed_out).remove(&id);
                    status
                }
            };
            reporter.status(status);
        });
        Ok(Box::new(AcpProcess(commands)))
    }
}

/// What keeps the project's own settings of the agent from loading in a
/// project the person does not trust.
fn untrusted_env(agent: &AcpAgent, spec: &AgentSpec) -> Vec<(OsString, Option<OsString>)> {
    let set = agent.known.map_or(&[][..], |k| k.untrusted_env);
    set.iter()
        .filter(|_| !spec.trusted)
        .map(|(name, value)| (OsString::from(name), Some(OsString::from(value))))
        .collect()
}

/// The session's own variables: [`untrusted_env`], then
/// [`NO_PROMPTS_ENV`], so the agent's commands never wait for a terminal.
fn session_env(agent: &AcpAgent, spec: &AgentSpec) -> Vec<(OsString, Option<OsString>)> {
    let no_prompts = NO_PROMPTS_ENV
        .iter()
        .map(|(name, value)| (OsString::from(name), Some(OsString::from(value))));
    untrusted_env(agent, spec)
        .into_iter()
        .chain(no_prompts)
        .collect()
}

/// The first of the agent's project settings folders that would load in a
/// session in a project the person does not trust: in the work dir or any
/// folder above it up to its repository's root (the first with `.git`), as
/// Codex looks for them. One that cannot be checked counts as there.
fn untrusted_refused(agent: &AcpAgent, spec: &AgentSpec) -> Option<PathBuf> {
    if spec.trusted {
        return None;
    }
    let folders = agent.known.map_or(&[][..], |k| k.untrusted_refused);
    if folders.is_empty() {
        return None;
    }
    project::searched(&spec.cwd, folders).0.into_iter().next()
}

/// Ovra's own `PATH`, for `find` when the login shell's is unknown.
#[allow(non_snake_case)]
fn PATH() -> Option<OsString> {
    std::env::var_os("PATH")
}

/// The program to run: a path as given, or a bare name looked up in the
/// absolute directories of the login shell's `PATH` (else `inherited`).
/// `None` when no executable file of that name is there.
fn find(program: &Path, inherited: Option<OsString>) -> Option<PathBuf> {
    if program.components().count() != 1 || program.is_absolute() {
        return Some(program.to_path_buf());
    }
    let dirs = ovra_core::child_path::absolute(inherited);
    std::env::split_paths(&dirs)
        .flat_map(|dir| names(program).into_iter().map(move |n| dir.join(n)))
        .find(|candidate| executable(candidate))
}

#[cfg(windows)]
fn names(program: &Path) -> Vec<PathBuf> {
    ["exe", "cmd", "bat"]
        .iter()
        .map(|ext| program.with_extension(ext))
        .chain([program.to_path_buf()])
        .collect()
}

#[cfg(not(windows))]
fn names(program: &Path) -> Vec<PathBuf> {
    vec![program.to_path_buf()]
}

#[cfg(unix)]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn executable(path: &Path) -> bool {
    path.is_file()
}

/// How long a setup check may take.
const CHECK_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

fn setup_of(
    path: Option<String>,
    executable: Option<String>,
    version: Option<String>,
    state: SetupState,
) -> AgentSetup {
    AgentSetup {
        path,
        executable,
        version,
        state,
        billing: None,
        api_key_in_env: false,
        install: None,
    }
}

/// The first word of `out` that reads like a version (`0.71.1`).
fn version(out: &str) -> Option<String> {
    out.split_whitespace()
        .map(|w| w.trim_start_matches('v'))
        .find(|w| {
            let parts: Vec<_> = w.split('.').collect();
            parts.len() >= 2
                && parts
                    .iter()
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_owned)
}

/// What `spec` asks for that an ACP session cannot do, if anything: it is
/// refused rather than run without it (docs/specs/acp-adapter.md, not goals
/// for v1).
/// `unsandboxed`: it would run without a sandbox ([`UNSANDBOXED`]).
fn unsupported(agent: &AcpAgent, spec: &AgentSpec, unsandboxed: bool) -> Option<&'static str> {
    if spec.mode == SessionMode::Research && research(agent, spec).is_none() {
        Some("run research sessions")
    } else if unsandboxed && spec.mode == SessionMode::Direct && !spec.outside_sandbox {
        // Without a sandbox nothing holds it to Ovra's answers: only its
        // own copy, or reading, unless the project's switch let it work
        // in the folder (the core then sets `outside_sandbox`).
        Some("work in the project's folder without a sandbox; it works on its own copy")
    } else if spec.tools.is_some() && !cfg!(unix) {
        Some("use Ovra's IDE tools here")
    } else if spec.tools.is_some() && !unsandboxed && !cfg!(target_os = "linux") {
        // The bridge reaches its socket from no sandbox but Linux's yet.
        Some("use Ovra's IDE tools in this sandbox")
    } else if spec.resume.is_some() {
        Some("resume a session")
    } else if spec.config_dir.is_some() {
        Some("run with another account")
    } else if !spec.add_dirs.is_empty() || !spec.sandbox.more_work_dirs.is_empty() {
        Some("work in several repositories")
    } else {
        None
    }
}

/// What keeps `agent` to reading, in a research session of its own kind.
fn research(agent: &AcpAgent, spec: &AgentSpec) -> Option<agents::Research> {
    (spec.mode == SessionMode::Research)
        .then_some(agent.known?.research)
        .flatten()
}

/// Runs `session` on a task of its own, so that a panic in it still ends
/// the session as failed (which stops its netproxy and drops what it asked).
async fn guarded(session: impl Future<Output = AgentStatus> + Send + 'static) -> AgentStatus {
    tokio::spawn(session)
        .await
        .unwrap_or_else(|e| AgentStatus::Failed {
            message: format!("the session ended unexpectedly: {e}"),
        })
}

/// What the session's sandbox shows: the core's profile with the agent's
/// own state.
fn profile(agent: &AcpAgent, spec: &AgentSpec, tools: Option<&Path>) -> SandboxProfile {
    let mut read = spec.sandbox.read.clone();
    read.extend(tools.map(Path::to_path_buf));
    SandboxProfile {
        agent_state: Some(AgentState {
            lists: agent.lists,
            config_dir: None,
        }),
        read,
        ..spec.sandbox.clone()
    }
}

/// Runs one session from spawn to exit; returns its final state.
async fn session(
    agent: AcpAgent,
    sandbox: &dyn Sandbox,
    spec: AgentSpec,
    host: AgentHost,
    commands: mpsc::UnboundedReceiver<Command>,
    bridge: Option<PathBuf>,
) -> AgentStatus {
    let failed = |message: String| AgentStatus::Failed { message };
    let name = agent.info.name.clone();
    let asked = spec
        .executable
        .clone()
        .unwrap_or_else(|| agent.program.clone());
    // The sandbox wraps an absolute path: it has no `PATH` of the host's.
    let Some(program) = find(&asked, PATH()) else {
        return failed(format!(
            "{name} is not installed: Ovra did not find {} on PATH",
            asked.display()
        ));
    };
    // Ovra's IDE tools: a bridge the agent starts in its sandbox, to a
    // socket only this session's sandbox has.
    #[cfg(not(unix))]
    let _ = bridge;
    #[cfg(unix)]
    let tools = match spec.tools {
        Some(role) => match (
            bridge::Bridge::start(role, host.clone()),
            bridge.map_or_else(std::env::current_exe, Ok),
        ) {
            (Ok(bridge), Ok(program)) => Some((bridge, program)),
            (Err(e), _) | (_, Err(e)) => {
                return failed(format!("could not give {name} Ovra's tools: {e}"));
            }
        },
        None => None,
    };
    #[cfg(unix)]
    let (servers, tools_dir) = match &tools {
        Some((bridge, program)) => (vec![bridge.server(program)], Some(bridge.dir())),
        None => (Vec::new(), None),
    };
    #[cfg(not(unix))]
    let (servers, tools_dir): (Vec<serde_json::Value>, Option<&Path>) = (Vec::new(), None);
    let research = research(&agent, &spec);
    let mut args = agent.args.clone();
    args.extend(research.iter().flat_map(|r| r.args).map(OsString::from));
    let line = CommandLine {
        program,
        args,
        env: session_env(&agent, &spec),
        cwd: spec.cwd.clone(),
    };
    let outer = std::env::vars_os().map(|(name, _)| name);
    let line = match contained(sandbox, &agent, &spec, line, tools_dir, UNSANDBOXED, outer) {
        Ok((line, report)) => {
            host.sandboxed(report);
            line
        }
        Err(message) => return failed(message),
    };
    let mut process = Process::new(&line.program);
    process.args(&line.args).current_dir(&line.cwd);
    // The login shell's `PATH`, then the line's: a sandbox's own wins.
    for (variable, value) in ovra_core::child_path::env(&line.env) {
        match value {
            Some(value) => process.env(variable, value),
            None => process.env_remove(variable),
        };
    }
    let child = process
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match child {
        Ok(child) => child,
        Err(e) => return failed(format!("could not start {}: {e}", line.program.display())),
    };
    if let Some(pid) = child.id() {
        host.process(pid);
    }
    let (Some(stdin), Some(stdout), Some(stderr)) =
        (child.stdin.take(), child.stdout.take(), child.stderr.take())
    else {
        return failed(format!("{name} started without pipes"));
    };
    let stderr = tokio::spawn(stderr_tail(stderr));
    let ended = driver::run(
        BufReader::new(stdout),
        stdin,
        driver::Opening {
            cwd: spec.cwd,
            servers,
            prompt: ovra_core::services::with_note(spec.prompt, spec.note.as_deref()),
            research,
        },
        host,
        commands,
    )
    .await;
    // An agent that ignored a stop or broke the protocol is not waited on;
    // one that closed stdout gets the grace period to exit.
    if !matches!(ended, Ended::Closed { .. }) {
        let _ = child.start_kill();
    }
    let exit = match tokio::time::timeout(STOP_GRACE, child.wait()).await {
        Ok(exit) => exit,
        Err(_) => {
            let _ = child.start_kill();
            child.wait().await
        }
    };
    // What it started may keep stderr open.
    let stderr = tokio::time::timeout(STOP_GRACE, stderr)
        .await
        .ok()
        .and_then(std::result::Result::ok)
        .unwrap_or_default();
    match (ended, exit) {
        (Ended::Closed { stopped: true } | Ended::Unresponsive, _) => AgentStatus::Stopped,
        (Ended::Failed(message), _) => failed(join(message, &stderr)),
        (Ended::Closed { stopped: false }, Ok(exit)) if exit.success() => AgentStatus::Stopped,
        (Ended::Closed { stopped: false }, Ok(exit)) => {
            failed(join(format!("{name} exited with {exit}"), &stderr))
        }
        (Ended::Closed { stopped: false }, Err(e)) => {
            failed(format!("{name} did not exit cleanly: {e}"))
        }
    }
}

/// `line` wrapped by the sandbox, with the report the session shows.
/// Without a sandbox, where agents may run so (`unsandboxed`), it runs as
/// the person's own terminal would, only in its own copy or reading
/// ([`unsupported`] refuses the rest), with the person's environment
/// `outer` but anything of Claude's (ADR 0006). An available sandbox that
/// cannot wrap it fails: it never runs unsandboxed instead.
fn contained(
    sandbox: &dyn Sandbox,
    agent: &AcpAgent,
    spec: &AgentSpec,
    line: CommandLine,
    tools_dir: Option<&Path>,
    unsandboxed: bool,
    outer: impl IntoIterator<Item = OsString>,
) -> std::result::Result<(CommandLine, Option<SandboxReport>), String> {
    match sandbox.status() {
        SandboxStatus::Available { name, gaps } => sandbox
            .wrap(&profile(agent, spec, tools_dir), line)
            .map(|line| {
                let report = SandboxReport {
                    name,
                    network: network(&spec.sandbox.network),
                    gaps,
                };
                (line, Some(report))
            })
            .map_err(|e| {
                format!(
                    "the sandbox could not wrap {}: {}",
                    agent.info.name, e.message
                )
            }),
        SandboxStatus::Unavailable { reason } if !unsandboxed => Err(format!(
            "{} runs only inside the sandbox, which is not available here: {reason}",
            agent.info.name
        )),
        SandboxStatus::Unavailable { .. } => {
            let mut env: Vec<(OsString, Option<OsString>)> = outer
                .into_iter()
                .filter(|name| claudes(name))
                .map(|name| (name, None))
                .collect();
            env.extend(line.env);
            Ok((CommandLine { env, ..line }, None))
        }
    }
}

/// Whether a variable may belong to Claude's login or configuration, which
/// no other agent gets (ADR 0006): every `ANTHROPIC_` and `CLAUDE` name, in
/// any case (Windows names are not case-sensitive).
fn claudes(name: &OsStr) -> bool {
    let name = name.to_string_lossy().to_ascii_uppercase();
    name.starts_with("ANTHROPIC_") || name.starts_with("CLAUDE")
}

fn network(network: &ProfileNetwork) -> SandboxNetwork {
    match network {
        ProfileNetwork::Blocked => SandboxNetwork::Blocked,
        ProfileNetwork::Proxy { .. } => SandboxNetwork::Proxy,
        ProfileNetwork::Open => SandboxNetwork::Open,
    }
}

/// Reads `stderr` to its end, whatever it holds, and returns the tail of
/// it as text. Only the last bytes are kept, so the agent's stderr cannot
/// take Ovra's memory.
async fn stderr_tail(mut stderr: impl AsyncRead + Unpin) -> String {
    // A char is at most four bytes.
    let keep = STDERR_TAIL * 4;
    let mut kept = Vec::new();
    let mut chunk = [0u8; 8192];
    while let Ok(n @ 1..) = stderr.read(&mut chunk).await {
        kept.extend_from_slice(&chunk[..n]);
        if kept.len() > 2 * keep {
            kept.drain(..kept.len() - keep);
        }
    }
    let start = kept.len().saturating_sub(keep);
    tail(&String::from_utf8_lossy(&kept[start..]))
}

fn tail(text: &str) -> String {
    let text = text.trim();
    match text.char_indices().rev().nth(STDERR_TAIL) {
        Some((cut, _)) => format!("…{}", &text[cut..]),
        None => text.to_owned(),
    }
}

fn join(message: String, stderr: &str) -> String {
    if stderr.is_empty() {
        message
    } else {
        format!("{message}: {stderr}")
    }
}

/// The handle the core keeps; dropping it stops the session.
#[derive(Debug)]
struct AcpProcess(mpsc::UnboundedSender<Command>);

impl AcpProcess {
    fn command(&self, command: Command) -> Result<()> {
        self.0
            .send(command)
            .map_err(|_| ProtocolError::new(ErrorCode::Conflict, "the session has ended"))
    }
}

impl RunningAgent for AcpProcess {
    fn send(&self, text: String) -> Result<()> {
        self.command(Command::Send(text))
    }
    fn interrupt(&self) -> Result<()> {
        self.command(Command::Interrupt)
    }
    fn stop(&self) {
        let _ = self.command(Command::Stop);
    }
}

#[cfg(test)]
mod tests;
