//! Runs agent sessions. Claude sessions are `claude -p` processes from the
//! user's own Claude Code installation, driven over stream-json on stdio
//! (ADR 0006, `docs/specs/claude-cli-protocol.md`).
//! Contract: `ovra_core::services::AgentRuntime`; fake:
//! `ovra_core::fakes::ScriptedAgent`.

mod aside;
mod claude_ai;
mod claude_lists;
mod cloud;
mod contain;
mod conversations;
mod crossing;
mod detect;
mod driver;
mod env;
mod launch;
mod market;
mod own_servers;
mod peers;
mod plugins;
mod policy;
mod project;
mod relay;
mod rules;
mod sign_in;
mod terminal;
mod tools;
mod tree;
mod watches;
mod wire;

pub use terminal::claude_hook_if_asked;

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;

use ovra_core::protocol::agents::{
    AgentKind, AgentSetup, AgentStatus, BackgroundOutput, Capabilities, ContextBreakdown,
    PlanWindow, ProjectAgentConfig, ProviderInfo, SandboxNetwork, SandboxReport,
    TerminalConversation, ToolCall,
};
use ovra_core::protocol::catalog::Plugin;
use ovra_core::protocol::levels::Level;
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{
    AgentHost, AgentImage, AgentRuntime, AgentSpec, BoxFuture, CommandLine, MarketListing,
    PluginAccount, ProfileNetwork, Result, ResumeCommand, RunningAgent, Sandbox, SandboxStatus,
};
use tokio::io::{AsyncReadExt, BufReader};
use tokio::sync::mpsc;

use crate::driver::{Ask, Command, Ended};
use crate::launch::Conversation;

/// How much of the process's stderr a failure message keeps.
const STDERR_TAIL: usize = 2000;

/// Starts Claude sessions with the user's `claude` executable.
#[derive(Debug)]
pub struct ClaudeCli {
    /// Used when the user chose no path; `None` searches for `claude`.
    executable: Option<PathBuf>,
    /// Wraps every session's process (`docs/specs/security.md`).
    sandbox: Arc<dyn Sandbox>,
    /// The program a terminal session runs as its hooks; `None`: Ovra's
    /// own, which calls [`claude_hook_if_asked`] first thing.
    hook: Option<PathBuf>,
    /// The last market listing, so a search does not run `claude` again.
    market: Arc<market::Cache>,
    /// Opens the page of a sign-in (`sign_in::run`).
    open_page: sign_in::OpenPage,
}

impl ClaudeCli {
    pub fn new(executable: Option<PathBuf>, sandbox: Arc<dyn Sandbox>) -> Self {
        Self {
            executable,
            sandbox,
            hook: None,
            market: Arc::default(),
            open_page: sign_in::OpenPage::default(),
        }
    }

    /// Runs `program` as the hooks of terminal sessions instead of Ovra's
    /// own program, for tests that have no Ovra program.
    #[must_use]
    pub fn with_hook_program(mut self, program: PathBuf) -> Self {
        self.hook = Some(program);
        self
    }

    /// Hands sign-in pages to `open_page` instead of the browser.
    #[cfg(all(test, unix))]
    fn with_open_page(mut self, open_page: sign_in::OpenPage) -> Self {
        self.open_page = open_page;
        self
    }

    /// Continues the Claude Code session `id` (its own session id, not
    /// Ovra's) with `spec.prompt`; `fork` branches it into a new session.
    pub fn resume(
        &self,
        spec: AgentSpec,
        host: AgentHost,
        id: String,
        fork: bool,
    ) -> Result<Box<dyn RunningAgent>> {
        self.launch(spec, host, Conversation::Resume { id, fork })
    }

    fn launch(
        &self,
        spec: AgentSpec,
        host: AgentHost,
        conversation: Conversation,
    ) -> Result<Box<dyn RunningAgent>> {
        if tokio::runtime::Handle::try_current().is_err() {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                "agent sessions need a Tokio runtime",
            ));
        }
        let executable = spec.executable.clone().or_else(|| self.executable.clone());
        let sandbox = self.sandbox.clone();
        if spec.terminal {
            return self.launch_terminal(executable, spec, host, conversation);
        }
        let (commands, rx) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            let status = session(executable, sandbox, spec, conversation, host.clone(), rx).await;
            host.status(status);
        });
        Ok(Box::new(ClaudeProcess(commands)))
    }
}

impl ClaudeCli {
    /// [`Self::launch`] for a session in a terminal
    /// (`docs/specs/claude-terminal-fallback.md`).
    fn launch_terminal(
        &self,
        executable: Option<PathBuf>,
        spec: AgentSpec,
        host: AgentHost,
        conversation: Conversation,
    ) -> Result<Box<dyn RunningAgent>> {
        let program = match &self.hook {
            Some(program) => program.clone(),
            None => std::env::current_exe().map_err(|e| {
                ProtocolError::new(ErrorCode::Internal, format!("Ovra cannot find itself: {e}"))
            })?,
        };
        let (commands, rx) = mpsc::unbounded_channel();
        let sandbox = self.sandbox.clone();
        tokio::spawn(async move {
            let status = match found(executable.as_deref()).await {
                Ok(executable) => {
                    terminal::session(
                        executable,
                        &*sandbox,
                        spec,
                        conversation,
                        program,
                        host.clone(),
                        rx,
                    )
                    .await
                }
                Err(message) => AgentStatus::Failed { message },
            };
            host.status(status);
        });
        Ok(Box::new(TerminalProcess(commands)))
    }
}

/// The `claude` to run, of a supported version.
async fn found(chosen: Option<&std::path::Path>) -> std::result::Result<PathBuf, String> {
    let executable = detect::find(chosen, &detect::Env::current()).map_err(|p| p.to_string())?;
    detect::check_version(&executable)
        .await
        .map_err(|p| p.to_string())?;
    Ok(executable)
}

/// What Claude sessions through the CLI can do (ADR 0006, ADR 0011):
/// everything Ovra knows how to use.
const CLAUDE: Capabilities = Capabilities {
    approvals: true,
    enforced_policy: true,
    ide_tools: true,
    read_only_role: true,
    resume: true,
    fork: true,
    interrupt: true,
    text_deltas: true,
    subagents: true,
    usage: true,
    cost: true,
    billing: true,
    accounts: true,
    images: true,
    folder_when_allowed: false,
};

/// An account's own folder: its `CLAUDE_CONFIG_DIR`, else `~/.claude`.
fn account_dir(config_dir: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    config_dir.or_else(|| home.map(|h| h.join(".claude")))
}

impl AgentRuntime for ClaudeCli {
    fn providers(&self) -> Vec<ProviderInfo> {
        vec![ProviderInfo {
            id: AgentKind::Claude,
            name: "Claude".to_owned(),
            capabilities: CLAUDE,
            // Hooks run through a POSIX shell; not on Windows yet.
            terminal: cfg!(unix).then_some(terminal::CAPABILITIES),
        }]
    }

    /// Starts a new Claude session with an id Ovra chooses, or continues
    /// `spec.resume`, which keeps its id. Either way the core learns the id.
    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>> {
        let conversation = Conversation::for_spec(&spec);
        host.agent_session(conversation.id().to_owned());
        self.launch(spec, host, conversation)
    }

    fn setup(
        &self,
        _agent: AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
    ) -> BoxFuture<'_, AgentSetup> {
        let chosen = path.or_else(|| self.executable.clone());
        let sandbox = self.sandbox.clone();
        Box::pin(async move {
            let env = detect::Env::current();
            let setup = detect::setup(chosen, config_dir.as_deref(), &env).await;
            let account = account_dir(config_dir, env.home);
            sign_in::sandboxed(setup, &*sandbox, account.as_deref())
        })
    }

    fn sign_in(
        &self,
        agent: AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        network: ProfileNetwork,
    ) -> BoxFuture<'_, Result<()>> {
        let chosen = path.or_else(|| self.executable.clone());
        let sandbox = self.sandbox.clone();
        let open_page = self.open_page.clone();
        Box::pin(async move {
            if agent != AgentKind::Claude {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "only Claude signs in through Ovra",
                ));
            }
            let executable = found(chosen.as_deref())
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Unavailable, e))?;
            sign_in::run(&executable, &*sandbox, config_dir, network, open_page).await
        })
    }

    fn conversations(
        &self,
        agent: AgentKind,
        cwd: PathBuf,
        config_dir: Option<PathBuf>,
        limit: usize,
    ) -> BoxFuture<'_, Vec<TerminalConversation>> {
        Box::pin(async move {
            let Some(account) =
                conversations::account_dir(config_dir).filter(|_| agent == AgentKind::Claude)
            else {
                return Vec::new();
            };
            tokio::task::spawn_blocking(move || conversations::list(&account, &cwd, limit))
                .await
                .unwrap_or_default()
        })
    }

    /// The person's `claude --resume <id>`, found as Ovra finds it for its
    /// sessions, run in the terminal outside the sandbox.
    fn resume_command(&self, resume: ResumeCommand) -> BoxFuture<'_, Result<CommandLine>> {
        let chosen = resume
            .executable
            .clone()
            .or_else(|| self.executable.clone());
        Box::pin(async move {
            if resume.agent != AgentKind::Claude || !conversations::is_id(&resume.id) {
                return Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "this is no Claude conversation that a terminal can continue",
                ));
            }
            let executable = found(chosen.as_deref())
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Unavailable, e))?;
            Ok(launch::line(
                &executable,
                conversations::resume_args(&resume.id, resume.trusted),
                &resume.cwd,
                resume.config_dir.as_deref(),
            ))
        })
    }

    fn tool_call(&self, agent: AgentKind, name: &str, input: &serde_json::Value) -> ToolCall {
        match agent {
            AgentKind::Claude => tools::tool(name, input.clone()).call,
            // Another provider's sessions never ran here, and a cloud
            // session's tools run in the cloud.
            AgentKind::Gemini | AgentKind::Codex | AgentKind::ClaudeCloud => ToolCall::default(),
        }
    }

    fn account_dir(&self, config_dir: Option<PathBuf>) -> Option<PathBuf> {
        account_dir(config_dir, detect::Env::current().home)
    }

    fn config_dirs(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async move {
            let env = detect::Env::current();
            tokio::task::spawn_blocking(move || detect::config_dirs(&env))
                .await
                .unwrap_or_default()
        })
    }

    fn aside(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        if spec.resume.is_none() {
            return Box::pin(async {
                Err(ProtocolError::new(
                    ErrorCode::BadRequest,
                    "a side question needs a conversation",
                ))
            });
        }
        let executable = spec.executable.clone().or_else(|| self.executable.clone());
        Box::pin(aside::answer(executable, self.sandbox.clone(), spec))
    }

    fn cloud_start(
        &self,
        start: ovra_core::services::CloudStart,
    ) -> BoxFuture<'_, Result<ovra_core::services::CloudSession>> {
        Box::pin(cloud::start(self.executable.clone(), start))
    }

    fn cloud_send(&self, send: ovra_core::services::CloudSend) -> BoxFuture<'_, Result<()>> {
        Box::pin(cloud::send(self.executable.clone(), send))
    }

    fn ask_once(&self, mut spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        spec.resume = None;
        let executable = spec.executable.clone().or_else(|| self.executable.clone());
        Box::pin(aside::answer(executable, self.sandbox.clone(), spec))
    }

    fn answer_once(&self, mut spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        spec.resume = None;
        let executable = spec.executable.clone().or_else(|| self.executable.clone());
        let args = aside::lookup_args(spec.level);
        Box::pin(aside::run(executable, self.sandbox.clone(), spec, args))
    }

    fn answer_streaming(
        &self,
        mut spec: AgentSpec,
        partial: ovra_core::services::Partial,
    ) -> BoxFuture<'_, Result<String>> {
        spec.resume = None;
        let executable = spec.executable.clone().or_else(|| self.executable.clone());
        let args = aside::streaming_lookup_args(spec.level);
        let args = if spec.no_web {
            args
        } else {
            aside::with_web(args)
        };
        Box::pin(aside::run_streaming(
            executable,
            self.sandbox.clone(),
            spec,
            args,
            partial,
        ))
    }

    fn converse(
        &self,
        spec: AgentSpec,
        partial: ovra_core::services::Partial,
    ) -> BoxFuture<'_, Result<ovra_core::services::Conversed>> {
        let executable = spec.executable.clone().or_else(|| self.executable.clone());
        let line = converse_args(
            &spec,
            detect::Env::current().home.as_deref(),
            std::env::var_os(claude_ai::ARTIFACT_VAR).as_deref(),
        );
        Box::pin(aside::run_kept(
            executable,
            self.sandbox.clone(),
            spec,
            line,
            partial,
        ))
    }

    fn own_servers(
        &self,
        config_dir: Option<PathBuf>,
        root: PathBuf,
    ) -> BoxFuture<'_, Vec<ovra_core::services::OwnServer>> {
        Box::pin(async move {
            let home = detect::Env::current().home;
            tokio::task::spawn_blocking(move || {
                own_servers::of(config_dir.as_deref(), home.as_deref(), &root)
            })
            .await
            .unwrap_or_default()
        })
    }

    fn plugins(&self, config_dir: Option<PathBuf>) -> BoxFuture<'_, Vec<Plugin>> {
        Box::pin(async move {
            let Some(account) = market::account(config_dir) else {
                return Vec::new();
            };
            tokio::task::spawn_blocking(move || plugins::installed(&account))
                .await
                .unwrap_or_default()
        })
    }

    fn market(
        &self,
        agent: AgentKind,
        account: PluginAccount,
    ) -> BoxFuture<'_, Result<MarketListing>> {
        let chosen = account.executable.or_else(|| self.executable.clone());
        let cache = self.market.clone();
        Box::pin(async move {
            claude_only(agent)?;
            let executable = found(chosen.as_deref())
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Unavailable, e))?;
            market::list(&executable, account.config_dir.as_deref(), &cache).await
        })
    }

    fn install_plugin(
        &self,
        agent: AgentKind,
        account: PluginAccount,
        id: String,
        accept: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        let chosen = account.executable.or_else(|| self.executable.clone());
        Box::pin(async move {
            claude_only(agent)?;
            let executable = found(chosen.as_deref())
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Unavailable, e))?;
            self.market.clear();
            market::install(
                &executable,
                account.config_dir.as_deref(),
                &id,
                accept.as_deref(),
            )
            .await
        })
    }

    fn add_marketplace(
        &self,
        agent: AgentKind,
        account: PluginAccount,
        source: String,
    ) -> BoxFuture<'_, Result<()>> {
        let chosen = account.executable.or_else(|| self.executable.clone());
        Box::pin(async move {
            claude_only(agent)?;
            let executable = found(chosen.as_deref())
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Unavailable, e))?;
            self.market.clear();
            market::add(&executable, account.config_dir.as_deref(), &source).await
        })
    }

    fn project_config(&self, root: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || project::inspect(&root))
                .await
                .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))
        })
    }
}

fn claude_only(agent: AgentKind) -> Result<()> {
    match agent {
        AgentKind::Claude => Ok(()),
        AgentKind::Gemini | AgentKind::Codex | AgentKind::ClaudeCloud => Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "Ovra installs Claude plugins only",
        )),
    }
}

/// Runs one session from version check to exit; returns its final state.
async fn session(
    chosen: Option<PathBuf>,
    container_sandbox: Arc<dyn Sandbox>,
    spec: AgentSpec,
    conversation: Conversation,
    host: AgentHost,
    commands: mpsc::UnboundedReceiver<Command>,
) -> AgentStatus {
    let sandbox = &*container_sandbox;
    let failed = |message: String| AgentStatus::Failed { message };
    let executable = match found(chosen.as_deref()).await {
        Ok(executable) => executable,
        Err(message) => return failed(message),
    };
    let home = detect::Env::current().home;
    let own = std::env::var_os(claude_ai::ARTIFACT_VAR);
    let line = session_line(
        &executable,
        &spec,
        &conversation,
        (home.as_deref(), own.as_deref()),
    );
    // A session no sandbox contains gets a temporary folder of its own
    // (`TMPDIR`), removed when it exits; full access lets it work there
    // unasked (ADR 0019).
    let (line, own_temp, wrapped) = match contained(sandbox, &spec, &launch::profile(&spec), line) {
        Ok((line, report)) => {
            let unsandboxed = report.is_none();
            host.sandboxed(report);
            let temp = unsandboxed
                .then(|| tempfile::Builder::new().prefix("ovra-task-").tempdir().ok())
                .flatten();
            match temp {
                Some(temp) => (
                    env::with_temp(line, temp.path(), cfg!(windows)),
                    Some(temp),
                    false,
                ),
                // Only Linux's sandbox puts a wrapper with its own process
                // namespace above `claude`; Seatbelt execs it in place.
                None => (line, None, !unsandboxed && cfg!(target_os = "linux")),
            }
        }
        // Not reported: the session never ran, and a resume already
        // dropped the last run's report.
        Err(message) => return failed(message),
    };
    let child = launch::spawnable(&line)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn();
    let mut child = match child {
        Ok(child) => tree::Owned::new(child, wrapped),
        Err(e) => return failed(format!("could not start {}: {e}", executable.display())),
    };
    // Its memory and CPU are counted with every command it runs.
    if let Some(pid) = child.id() {
        host.process(pid);
    }
    let (Some(stdin), Some(stdout), Some(mut stderr)) = child.pipes() else {
        return failed("claude started without pipes".to_owned());
    };
    let stderr = tokio::spawn(async move {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text).await;
        tail(&text)
    });
    let servers = relays(
        sandbox,
        &spec,
        own_temp.as_ref().map(tempfile::TempDir::path),
    );
    let rules = {
        let (cwd, config_dir) = (spec.cwd.clone(), spec.config_dir.clone());
        let project_settings =
            spec.trusted && spec.mode != ovra_core::protocol::agents::SessionMode::Research;
        let home =
            std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
        tokio::task::spawn_blocking(move || {
            rules::files(
                &cwd,
                config_dir.as_deref(),
                home.as_deref(),
                project_settings,
            )
        })
        .await
        .unwrap_or_default()
    };
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let contain = contain::Container::new(container_sandbox.clone(), &spec, home.as_deref());
    let ended = driver::run(
        BufReader::new(stdout),
        stdin,
        driver::Session {
            cwd: spec.cwd,
            host,
            ide: spec.tools,
            rules,
            contain,
            servers,
        },
        (spec.prompt, spec.images),
        commands,
    )
    .await;
    // A process that ignored a stop or broke the protocol is not waited
    // on; one that closed after a stop exits by itself, but the commands
    // it started end now.
    match ended {
        Ended::Closed { stopped: true } => child.end_commands(),
        Ended::Closed { stopped: false } => {}
        _ => child.kill(),
    }
    let exit = child.wait().await;
    drop(own_temp);
    let stderr = stderr.await.unwrap_or_default();
    match (ended, exit) {
        (Ended::Closed { stopped: true } | Ended::Unresponsive, _) => AgentStatus::Stopped,
        (Ended::Failed(message), _) => failed(message),
        (Ended::Closed { stopped: false }, Ok(exit)) if exit.success() => AgentStatus::Stopped,
        (Ended::Closed { stopped: false }, Ok(exit)) => {
            failed(join(format!("claude exited with {exit}"), &stderr))
        }
        (Ended::Closed { stopped: false }, Err(e)) => {
            failed(format!("claude did not exit cleanly: {e}"))
        }
    }
}

/// Starts the project's stdio servers `spec` gets, which `claude` was
/// told are `sdk` servers ([`launch::with_servers`], ADR 0041): each in the
/// session's sandbox as `claude`'s child would be, but without Claude's own
/// state (its login files and provider keys), and in `temp` where the
/// session has a temporary folder of its own. One that cannot start answers
/// `claude` with why.
fn relays(
    sandbox: &dyn Sandbox,
    spec: &AgentSpec,
    temp: Option<&std::path::Path>,
) -> relay::Servers {
    let mut servers = relay::Servers::default();
    if spec.mode == ovra_core::protocol::agents::SessionMode::Research {
        return servers;
    }
    let profile = ovra_core::services::SandboxProfile {
        agent_state: None,
        ..spec.sandbox.clone()
    };
    let path = ovra_core::child_path::absolute(std::env::var_os("PATH"));
    // `claude` is told of the first server of each name only
    // ([`launch::with_servers`]).
    let mut named = std::collections::HashSet::new();
    for server in &spec.servers {
        if !named.insert(server.name.as_str()) || !relay::relayed(server) {
            continue;
        }
        let Some(line) = relay::line(&server.definition, &spec.cwd) else {
            continue;
        };
        let line = match relay::runnable(line, &spec.cwd, &path) {
            Ok(line) => line,
            Err(why) => {
                servers.add(server.name.clone(), relay::Relay::failed(why), None);
                continue;
            }
        };
        let started = contained(sandbox, spec, &profile, line).and_then(|(line, report)| {
            let line = match temp {
                Some(temp) if report.is_none() => env::with_temp(line, temp, cfg!(windows)),
                _ => line,
            };
            let mut command = launch::spawnable(&line);
            command
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            #[cfg(unix)]
            command.process_group(0);
            let child = command
                .spawn()
                .map_err(|e| format!("could not start {}: {e}", line.program.display()))?;
            let wrapped = report.is_some() && cfg!(target_os = "linux");
            Ok(tree::Owned::new(child, wrapped))
        });
        let (relay, process) = match started {
            Ok(mut process) => match process.pipes() {
                (Some(stdin), Some(stdout), _) => (
                    relay::Relay::over(BufReader::new(stdout), stdin, &spec.cwd),
                    Some(process),
                ),
                _ => (
                    relay::Relay::failed("started without pipes".to_owned()),
                    None,
                ),
            },
            Err(why) => (relay::Relay::failed(why), None),
        };
        relay.turn_off(&server.tools_off);
        servers.add(server.name.clone(), relay, process);
    }
    servers
}

/// The command line of `spec`'s session in `conversation`, before a
/// sandbox wraps it; `home` and `own` as for [`claude_ai_args`].
fn session_line(
    executable: &std::path::Path,
    spec: &AgentSpec,
    conversation: &launch::Conversation,
    (home, own): (Option<&std::path::Path>, Option<&std::ffi::OsStr>),
) -> CommandLine {
    let args: Vec<std::ffi::OsString> = launch::with_servers(
        launch::with_mode(
            launch::args(
                conversation,
                spec.trusted,
                spec.tools,
                spec.mode == ovra_core::protocol::agents::SessionMode::Research,
                !spec.no_web,
                spec.level,
            ),
            spec,
        ),
        spec,
        true,
    )
    .into_iter()
    .chain(launch::add_dirs(&spec.add_dirs))
    .chain(launch::helper_args(spec.helpers))
    .chain(plugin_settings(spec))
    .collect();
    let (args, env) = claude_ai_args(args, spec, home, own);
    let args = launch::with_walls(args, &spec.walled, &spec.hidden);
    let args = launch::with_own_tools(args, spec);
    let mut line = launch::line(executable, args, &spec.cwd, spec.config_dir.as_deref());
    line.env.extend(env);
    launch::with_helper_env(line, spec.helpers)
}

/// The arguments and variables of a kept Coordinator turn. One that acts
/// gets the servers the core passed: the project's that are on and the
/// person's own (`docs/specs/coordinator-acts.md`), and, where it runs as
/// the person, their claude.ai connectors and Artifacts
/// (`docs/specs/claude-ai-reach.md`); `home` and `own` as for
/// [`claude_ai_args`].
fn converse_args(
    spec: &AgentSpec,
    home: Option<&std::path::Path>,
    own: Option<&std::ffi::OsStr>,
) -> (Vec<std::ffi::OsString>, aside::Env) {
    let acting = aside::acts(spec);
    let args = aside::kept_args(spec.level, spec.resume.as_deref(), acting);
    if !acting {
        return (args, Vec::new());
    }
    claude_ai_args(launch::with_servers(args, spec, false), spec, home, own)
}

/// `args` for `spec`'s session opened to the person's claude.ai
/// connectors and Artifacts where it [`claude_ai::reaches`] them, with the
/// variables that go with that; else as they are. `home` is the person's
/// home folder, `own` the Artifacts switch Ovra was started with.
fn claude_ai_args(
    args: Vec<std::ffi::OsString>,
    spec: &AgentSpec,
    home: Option<&std::path::Path>,
    own: Option<&std::ffi::OsStr>,
) -> (Vec<std::ffi::OsString>, aside::Env) {
    if !claude_ai::reaches(spec) {
        return (args, Vec::new());
    }
    let state = own_servers::state_file(spec.config_dir.as_deref(), home);
    match claude_ai::local_names(state.as_deref(), &spec.cwd) {
        Some(local) => (
            claude_ai::opened(args, &local),
            vec![claude_ai::artifacts(own)],
        ),
        None => (args, Vec::new()),
    }
}

/// `--settings` with the plugins turned off or on here
/// (`docs/specs/plugins.md`), if any, and what every session gets
/// ([`launch::settings_args`]).
fn plugin_settings(spec: &AgentSpec) -> Vec<std::ffi::OsString> {
    let account = market::account(spec.config_dir.clone());
    let enabled = plugins::enabled(&spec.plugins, account.as_deref());
    let mut settings = serde_json::json!({});
    if !enabled.is_empty() {
        settings["enabledPlugins"] = serde_json::Value::Object(enabled);
    }
    launch::settings_args(settings)
}

/// `line` wrapped by the session's sandbox, with the report the session
/// shows; without a sandbox, or at full access (ADR 0019), only the
/// environment allowlist. An available sandbox that cannot wrap it fails:
/// it never runs unsandboxed instead.
fn contained(
    sandbox: &dyn Sandbox,
    spec: &AgentSpec,
    profile: &ovra_core::services::SandboxProfile,
    line: CommandLine,
) -> std::result::Result<(CommandLine, Option<SandboxReport>), String> {
    if spec.outside_sandbox {
        let outer = std::env::vars_os().map(|(name, _)| name);
        return Ok((
            env::unsandboxed(line, outer, cfg!(windows), &spec.person_env),
            None,
        ));
    }
    let what = line
        .program
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    match sandbox.status() {
        SandboxStatus::Available { name, gaps } => sandbox
            .wrap(profile, line)
            .map(|line| {
                let report = SandboxReport {
                    name,
                    network: network(&spec.sandbox.network),
                    gaps,
                };
                (line, Some(report))
            })
            .map_err(|e| format!("the sandbox could not wrap {what}: {}", e.message)),
        SandboxStatus::Unavailable { .. } => {
            let outer = std::env::vars_os().map(|(name, _)| name);
            Ok((
                env::unsandboxed(line, outer, cfg!(windows), &spec.person_env),
                None,
            ))
        }
    }
}

fn network(network: &ProfileNetwork) -> SandboxNetwork {
    match network {
        ProfileNetwork::Blocked => SandboxNetwork::Blocked,
        ProfileNetwork::Proxy { .. } => SandboxNetwork::Proxy,
        ProfileNetwork::Open => SandboxNetwork::Open,
    }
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
struct ClaudeProcess(mpsc::UnboundedSender<Command>);

impl ClaudeProcess {
    fn command(&self, command: Command) -> Result<()> {
        self.0
            .send(command)
            .map_err(|_| ProtocolError::new(ErrorCode::Conflict, "the session has ended"))
    }

    /// Asks the CLI; the answer, or why there is none. An older CLI that
    /// does not know the question says so as an error.
    fn ask(&self, ask: Ask) -> impl Future<Output = Result<serde_json::Value>> + Send + 'static {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let sent = self.command(Command::Ask(ask, tx));
        async move {
            sent?;
            let answer = tokio::time::timeout(ASK_WAIT, rx).await.map_err(|_| {
                ProtocolError::new(ErrorCode::Unavailable, "claude did not answer in time")
            })?;
            answer
                .map_err(|_| ProtocolError::new(ErrorCode::Conflict, "the session has ended"))?
                .map_err(|e| ProtocolError::new(ErrorCode::Unavailable, e))
        }
    }
}

/// How long a question to a running CLI may take: `get_usage` asks the plan
/// over the network.
const ASK_WAIT: std::time::Duration = std::time::Duration::from_secs(15);

impl RunningAgent for ClaudeProcess {
    fn send(&self, text: String) -> Result<()> {
        self.command(Command::Send(text, Vec::new()))
    }
    fn send_with_images(&self, text: String, images: Vec<AgentImage>) -> Result<()> {
        self.command(Command::Send(text, images))
    }
    fn interrupt(&self) -> Result<()> {
        self.command(Command::Interrupt)
    }
    fn set_level(&self, level: Level) -> Result<()> {
        self.command(Command::Level(level))
    }
    fn context(&self) -> BoxFuture<'static, Result<ContextBreakdown>> {
        let answer = self.ask(Ask::Context);
        Box::pin(async move {
            wire::context_breakdown(&answer.await?).ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "claude did not say what fills it")
            })
        })
    }
    fn plan_usage(&self) -> BoxFuture<'static, Result<Vec<PlanWindow>>> {
        let answer = self.ask(Ask::Plan);
        Box::pin(async move { Ok(wire::plan_windows(&answer.await?)) })
    }
    fn background_output(&self, job: &str) -> BoxFuture<'static, Result<BackgroundOutput>> {
        let answer = self.ask(Ask::TaskOutput(job.to_owned()));
        Box::pin(async move {
            wire::task_output(&answer.await?).ok_or_else(|| {
                ProtocolError::new(ErrorCode::Unavailable, "claude did not send the output")
            })
        })
    }
    fn stop_background(&self, job: &str) -> Result<()> {
        self.command(Command::StopTask(job.to_owned()))
    }
    fn stop(&self) {
        let _ = self.command(Command::Stop);
    }
}

#[cfg(test)]
mod tests;

/// The handle the core keeps of a terminal session; dropping it stops it.
#[derive(Debug)]
struct TerminalProcess(mpsc::UnboundedSender<terminal::Command>);

impl TerminalProcess {
    fn command(&self, command: terminal::Command) -> Result<()> {
        self.0
            .send(command)
            .map_err(|_| ProtocolError::new(ErrorCode::Conflict, "the session has ended"))
    }
}

impl RunningAgent for TerminalProcess {
    fn send(&self, text: String) -> Result<()> {
        self.command(terminal::Command::Send(text))
    }
    fn screen_input(&self, data: &str) -> Result<()> {
        self.command(terminal::Command::Keys(data.to_owned()))
    }
    fn screen_resize(&self, size: ovra_core::protocol::terminals::TermSize) -> Result<()> {
        self.command(terminal::Command::Resize(size))
    }
    fn stop(&self) {
        let _ = self.command(terminal::Command::Stop);
    }
}
