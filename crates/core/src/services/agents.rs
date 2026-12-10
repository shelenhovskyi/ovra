//! Agent runtimes and running agents.

use super::*;
use crate::protocol::agents::{
    AgentKind, AgentSetup, ContextBreakdown, PlanWindow, ProjectAgentConfig, ProviderInfo,
    SetupState, ToolCall,
};
use crate::protocol::catalog::Plugin;
use crate::protocol::levels::Level;
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::PathBuf;

/// Starts agent sessions (implemented by `ovra-agent-runtime`). One runtime
/// serves every session of the agents it supports.
pub trait AgentRuntime: Send + Sync + Debug {
    /// The providers this runtime starts sessions of, with what they can
    /// do (ADR 0011). A runtime that names none starts none.
    fn providers(&self) -> Vec<ProviderInfo> {
        Vec::new()
    }
    /// Starts a session and returns at once; the agent then works in the
    /// background and reports through `host` until it ends.
    fn start(&self, spec: AgentSpec, host: AgentHost) -> Result<Box<dyn RunningAgent>>;
    /// Checks that `agent` can run here; `path` is the executable the user
    /// chose, `config_dir` the account's configuration folder (`None`: the
    /// default account). Runtimes that need nothing installed are always
    /// ready.
    fn setup(
        &self,
        agent: AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
    ) -> BoxFuture<'_, AgentSetup> {
        let _ = (agent, config_dir);
        Box::pin(async move {
            AgentSetup {
                path: path.map(|p| p.to_string_lossy().into_owned()),
                executable: None,
                version: None,
                state: SetupState::Ready,
                billing: None,
                api_key_in_env: false,
                install: None,
            }
        })
    }
    /// What the project at `root` would load once trusted. Runtimes without
    /// per-project configuration find nothing.
    fn project_config(&self, _root: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        Box::pin(async { Ok(ProjectAgentConfig::default()) })
    }
    /// What a tool call of `agent`'s, saved before transcripts carried it,
    /// does in shared terms (ADR 0011): the core asks when it loads such a
    /// transcript. Runtimes that never saved one leave it `other`.
    fn tool_call(&self, agent: AgentKind, name: &str, input: &serde_json::Value) -> ToolCall {
        let _ = (agent, name, input);
        ToolCall::default()
    }
    /// The conversations of `agent` in `cwd` that the account's folder
    /// keeps (`config_dir`; `None`: the default account's), newest first,
    /// at most `limit`: their ids, names and last change only, never
    /// anything of the login (ADR 0006). Runtimes that keep none find none.
    fn conversations(
        &self,
        agent: AgentKind,
        cwd: PathBuf,
        config_dir: Option<PathBuf>,
        limit: usize,
    ) -> BoxFuture<'_, Vec<crate::protocol::agents::TerminalConversation>> {
        let _ = (agent, cwd, config_dir, limit);
        Box::pin(async { Vec::new() })
    }
    /// The person's own command that continues conversation `id` of
    /// `agent` in a terminal in `cwd`, as they would type it: no sandbox,
    /// the agent asks them itself. `trusted`: the project's own agent
    /// settings may load there. Runtimes that cannot refuse.
    fn resume_command(&self, resume: ResumeCommand) -> BoxFuture<'_, Result<CommandLine>> {
        let _ = resume;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent cannot continue a conversation in a terminal",
            ))
        })
    }
    /// Signs the account whose folder is `config_dir` (`None`: the default
    /// account's) in for sandboxed agents (`docs/specs/sandbox-sign-in.md`):
    /// runs `agent`'s own sign-in through [`Sandbox::wrap_sign_in`] with
    /// `network` and waits for it to end. `path` is the executable the
    /// person chose. Fails with the agent's own message. Runtimes whose
    /// sandbox needs none refuse.
    fn sign_in(
        &self,
        agent: AgentKind,
        path: Option<PathBuf>,
        config_dir: Option<PathBuf>,
        network: ProfileNetwork,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (agent, path, config_dir, network);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent signs in by itself here",
            ))
        })
    }
    /// The folder of an account's own skills, subagents, commands, `CLAUDE.md`
    /// and settings: `config_dir`, or the default account's folder when it
    /// is `None`. Runtimes without accounts have none.
    fn account_dir(&self, config_dir: Option<PathBuf>) -> Option<PathBuf> {
        let _ = config_dir;
        None
    }
    /// The plugins and extensions of every agent this runtime serves,
    /// with what each brings; Claude's from the account at `config_dir`
    /// (`None`: the default one). Read from files only. Runtimes without
    /// plugins find none.
    fn plugins(&self, config_dir: Option<PathBuf>) -> BoxFuture<'_, Vec<Plugin>> {
        let _ = config_dir;
        Box::pin(async { Vec::new() })
    }
    /// The MCP servers Claude Code loads in every session of the account at
    /// `config_dir` (`None`: the default one): its state file's user
    /// servers and the local ones of the project at `root`, a local one
    /// winning by name (`docs/specs/person-env.md`). Nothing else of that
    /// file is read. Runtimes without such servers find none.
    fn own_servers(
        &self,
        config_dir: Option<PathBuf>,
        root: PathBuf,
    ) -> BoxFuture<'_, Vec<OwnServer>> {
        let _ = (config_dir, root);
        Box::pin(async { Vec::new() })
    }
    /// Every plugin of the marketplaces `agent`'s account knows, as its own
    /// CLI lists them; the core picks the ones Ovra installs from.
    fn market(
        &self,
        agent: AgentKind,
        account: PluginAccount,
    ) -> BoxFuture<'_, Result<MarketListing>> {
        let _ = (agent, account);
        Box::pin(async { Err(no_plugins()) })
    }
    /// Installs plugin `id` with `agent`'s own CLI for the whole account,
    /// then turns it off in the account's settings: the core turns it on
    /// per project. A command the install runs on this computer runs only
    /// when it is `accept`, the one the person saw; any other is refused.
    fn install_plugin(
        &self,
        agent: AgentKind,
        account: PluginAccount,
        id: String,
        accept: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (agent, account, id, accept);
        Box::pin(async { Err(no_plugins()) })
    }
    /// Adds a marketplace from `source` (`owner/repo`, or a git or https
    /// URL) with `agent`'s own CLI.
    fn add_marketplace(
        &self,
        agent: AgentKind,
        account: PluginAccount,
        source: String,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (agent, account, source);
        Box::pin(async { Err(no_plugins()) })
    }
    /// Configuration folders of other accounts found on this computer, as
    /// suggestions. Runtimes without accounts find none.
    fn config_dirs(&self) -> BoxFuture<'_, Vec<PathBuf>> {
        Box::pin(async { Vec::new() })
    }
    /// Answers a side question (`docs/specs/side-questions.md`): branches
    /// the conversation `spec.resume` as it is now, asks `spec.prompt` with
    /// no tools and returns the answer. The branch is not kept and the
    /// running session never sees it. Runtimes that cannot branch refuse.
    fn aside(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let _ = spec;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent cannot answer side questions",
            ))
        })
    }
    /// Asks `spec.prompt` once, in a new conversation that is not kept,
    /// with only the tools that read (`Read`, `Grep`, `Glob`) in `spec.cwd`
    /// and its sandbox, and returns the answer: the Coordinator answers
    /// the person's quick asks with it (`docs/specs/coordinator-answers.md`).
    /// Runtimes that cannot refuse, and the message starts a task.
    fn answer_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let _ = spec;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent cannot answer in the Coordinator conversation",
            ))
        })
    }
    /// [`Self::answer_once`], telling `partial` the answer's text so far
    /// each time it grows, so the person sees it being written. Runtimes
    /// that cannot stream answer once, at the end.
    fn answer_streaming(&self, spec: AgentSpec, partial: Partial) -> BoxFuture<'_, Result<String>> {
        let _ = partial;
        self.answer_once(spec)
    }
    /// [`Self::answer_streaming`] in a conversation that is kept: the
    /// Coordinator's one conversation per project (ADR 0028). It goes on
    /// with `spec.resume` when set, else starts one, and answers with the
    /// conversation's id to go on with next time and how many tokens of
    /// context the turn read. Runtimes that cannot keep one answer once,
    /// with no id.
    fn converse(&self, spec: AgentSpec, partial: Partial) -> BoxFuture<'_, Result<Conversed>> {
        let answer = self.answer_streaming(spec, partial);
        Box::pin(async move {
            Ok(Conversed {
                text: answer.await?,
                conversation: None,
                context_tokens: 0,
            })
        })
    }
    /// Asks `spec.prompt` once, in a new conversation with no tools that
    /// is not kept, and returns the answer: Ovra names tasks with it.
    /// Runtimes that cannot refuse, and the task keeps its first line.
    fn ask_once(&self, spec: AgentSpec) -> BoxFuture<'_, Result<String>> {
        let _ = spec;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent cannot name tasks",
            ))
        })
    }
    /// Starts a Claude cloud session (`claude --cloud`) for the GitHub
    /// remote and branch of `start.cwd` (ADR 0035); returns its id once
    /// the CLI printed it. The session runs on Anthropic's machines.
    fn cloud_start(&self, start: CloudStart) -> BoxFuture<'_, Result<CloudSession>> {
        let _ = start;
        Box::pin(async { Err(no_cloud()) })
    }
    /// Queues `send.text` into the cloud session `send.id`
    /// (`claude -p … --cloud <id>`); does not wait for its answer.
    fn cloud_send(&self, send: CloudSend) -> BoxFuture<'_, Result<()>> {
        let _ = send;
        Box::pin(async { Err(no_cloud()) })
    }
}

fn no_cloud() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "this agent starts no cloud sessions",
    )
}

/// A new cloud session: the person's `claude` (`executable`, else found
/// on `PATH`) with the account folder `config_dir`, run in `cwd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudStart {
    pub cwd: PathBuf,
    pub executable: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub prompt: String,
}

/// A started cloud session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudSession {
    /// `session_…`, as its page and its commits name it.
    pub id: String,
    /// Its page on claude.ai.
    pub url: String,
}

/// A message for a running cloud session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloudSend {
    pub executable: Option<PathBuf>,
    pub config_dir: Option<PathBuf>,
    pub id: String,
    pub text: String,
}

fn no_plugins() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "Ovra cannot install this agent's plugins",
    )
}

/// A started session, owned by the core.
pub trait RunningAgent: Send + Sync + Debug {
    /// Queues the next user message.
    fn send(&self, text: String) -> Result<()>;
    /// Queues the next user message with images; only a provider that
    /// sees images (`Capabilities::images`) gets any.
    fn send_with_images(&self, text: String, images: Vec<AgentImage>) -> Result<()> {
        if images.is_empty() {
            self.send(text)
        } else {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent cannot see images",
            ))
        }
    }
    /// Asks for `level` from the next message on.
    fn set_level(&self, level: Level) -> Result<()> {
        let _ = level;
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this agent cannot change its model while it runs",
        ))
    }
    /// Stops the current turn; the session then waits for the next message.
    fn interrupt(&self) -> Result<()> {
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this agent cannot be interrupted",
        ))
    }
    /// What fills the session's context now, by part, as the agent counts
    /// it (Claude's `/context`).
    fn context(&self) -> BoxFuture<'static, Result<ContextBreakdown>> {
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent does not say what fills its context",
            ))
        })
    }
    /// The usage windows of the plan that pays for the session; empty when
    /// it has none (an API key).
    fn plan_usage(&self) -> BoxFuture<'static, Result<Vec<PlanWindow>>> {
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this agent does not say how much of the plan is used",
            ))
        })
    }
    /// The end of what the background command `job` wrote.
    fn background_output(
        &self,
        job: &str,
    ) -> BoxFuture<'static, Result<crate::protocol::agents::BackgroundOutput>> {
        let _ = job;
        Box::pin(async { Err(no_background()) })
    }
    /// Stops the background command or subagent `job`; the session goes on.
    fn stop_background(&self, job: &str) -> Result<()> {
        let _ = job;
        Err(no_background())
    }
    /// Passes keys the person typed to a session's terminal
    /// (`docs/specs/claude-terminal-fallback.md`).
    fn screen_input(&self, data: &str) -> Result<()> {
        let _ = data;
        Err(no_screen())
    }
    /// Sets the size of a session's terminal.
    fn screen_resize(&self, size: crate::protocol::terminals::TermSize) -> Result<()> {
        let _ = size;
        Err(no_screen())
    }
    /// Ends the session. The runtime reports `stopped` through the host.
    fn stop(&self);
}

fn no_background() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "this agent does not run work in the background",
    )
}

fn no_screen() -> ProtocolError {
    ProtocolError::new(ErrorCode::Unavailable, "this session has no terminal")
}

impl AgentRuntime for Unavailable {
    fn start(&self, _: AgentSpec, _: AgentHost) -> Result<Box<dyn RunningAgent>> {
        self.err()
    }
    fn setup(
        &self,
        _: AgentKind,
        path: Option<PathBuf>,
        _: Option<PathBuf>,
    ) -> BoxFuture<'_, AgentSetup> {
        Box::pin(async move {
            AgentSetup {
                path: path.map(|p| p.to_string_lossy().into_owned()),
                executable: None,
                version: None,
                state: SetupState::Broken {
                    message: format!("{} is not available in this build", self.0),
                },
                billing: None,
                api_key_in_env: false,
                install: None,
            }
        })
    }
    fn project_config(&self, _: PathBuf) -> BoxFuture<'_, Result<ProjectAgentConfig>> {
        Box::pin(async move { self.err() })
    }
}
