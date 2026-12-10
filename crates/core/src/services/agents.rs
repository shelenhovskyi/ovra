//! Agent runtimes and running agents.

use super::*;
use crate::protocol::agents::{
    AgentKind, AgentSetup, ContextBreakdown, PlanWindow, ProjectAgentConfig, ProviderInfo,
    SessionId, SessionMode, SetupState, ToolCall,
};
use crate::protocol::catalog::{MarketPlugin, Plugin};
use crate::protocol::levels::Level;
use crate::protocol::{ErrorCode, ProtocolError};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Debug;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AgentSpec {
    pub session: SessionId,
    pub agent: AgentKind,
    pub mode: SessionMode,
    /// Absolute path the agent works in: the project root in direct mode.
    pub cwd: PathBuf,
    /// More folders the agent works in besides `cwd` (a worker's copies of
    /// linked repositories, `docs/specs/multi-repo.md`); a runtime that
    /// cannot add folders refuses a spec with any.
    pub add_dirs: Vec<PathBuf>,
    /// Folders of projects on the other side of the wall between groups
    /// (ADR 0038, amendment 2026-12-10): the agent's own file tools never
    /// read or change them, whatever the level or the person's settings.
    /// A runtime that cannot hold them back leaves the core's check alone.
    pub walled: Vec<PathBuf>,
    pub prompt: String,
    /// The executable the user chose for this agent, if any.
    pub executable: Option<PathBuf>,
    /// The configuration folder of the session's Claude account, given to
    /// `claude` as `CLAUDE_CONFIG_DIR`; `None` for the default account,
    /// which runs with the user's own setup (ADR 0006).
    pub config_dir: Option<PathBuf>,
    /// Ovra's IDE tools for the session, offered as the in-process MCP
    /// server `ovra` (`docs/specs/orchestration.md`); `None` for none.
    pub tools: Option<ToolRole>,
    /// Whether the project's own agent configuration may load: the user
    /// trusts the project and it has not changed since. Otherwise only the
    /// user's own settings load.
    pub trusted: bool,
    /// The agent's own id of a conversation to continue, as the runtime
    /// reported it through [`AgentHost::agent_session`]; `None` starts anew.
    pub resume: Option<String>,
    /// With `resume`: continue a copy of that conversation (a fork) that
    /// keeps it only up to this reply, as a go-back left it
    /// (`docs/specs/rewind.md`): set only from a point the runtime reported
    /// ([`AgentMessage::TurnEnd`]).
    pub resume_at: Option<String>,
    /// What the session may touch if the runtime sandboxes it.
    pub sandbox: SandboxProfile,
    /// Full access (ADR 0019): run as the person, outside the sandbox.
    /// Only a runtime whose every call Ovra decides honours it; an agent
    /// whose policy Ovra cannot enforce stays in its sandbox.
    pub outside_sandbox: bool,
    /// Full access with a sandbox that works (`docs/specs/task-boundary.md`):
    /// the agent runs outside it, each of its commands inside it, with the
    /// session's profile and no agent state. A runtime that cannot wrap a
    /// command refuses it. Read only with `outside_sandbox`.
    pub contain_commands: bool,
    /// Auto (ADR 0032): the agent runs in Claude's own auto mode, whose
    /// classifier decides what Ovra's rules leave open. Read only with
    /// `outside_sandbox`; a runtime without such a mode ignores it, and
    /// Ovra then decides as at Full access.
    pub auto_mode: bool,
    /// A research session without the web ([`SessionInfo::no_web`]).
    pub no_web: bool,
    /// The model, effort and context to ask for ([`SessionInfo::model`],
    /// `effort`, `context_size`); defaults for the account's.
    pub level: Level,
    /// Images that go with `prompt`, for a provider that sees images.
    pub images: Vec<AgentImage>,
    /// The project's own MCP servers the person turned on, as they were
    /// then (`docs/specs/project-mcp.md`); none for coordinators and
    /// research sessions.
    pub servers: Vec<ProjectServer>,
    /// Claude plugins turned off or on beyond the person's own settings
    /// (`docs/specs/plugins.md`).
    pub plugins: SessionPlugins,
    /// Start it in a terminal (`docs/specs/claude-terminal-fallback.md`):
    /// only for a provider with [`ProviderInfo::terminal`] capabilities.
    ///
    /// [`ProviderInfo::terminal`]: crate::protocol::agents::ProviderInfo::terminal
    pub terminal: bool,
    /// The project's policy as the session starts, for a runtime whose
    /// hook decides alone (a terminal session); `None` for the others. A
    /// side question (`AgentRuntime::aside`) carries it only to say it
    /// may read nothing (`agents/aside.rs`).
    pub policy: Option<crate::protocol::policy::Policy>,
    /// What of the person's own environment a session that runs without a
    /// sandbox gets (`docs/specs/person-env.md`).
    pub person_env: PersonEnv,
    /// Models for what runs beside a Claude session's own: its built-in
    /// subagents and its advisor (the project's Pace,
    /// `docs/specs/coordinator-setup.md` §4). Default leaves both to Claude.
    pub helpers: Helpers,
}

/// [`AgentSpec::helpers`]: `None` leaves each to Claude's own setting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Helpers {
    /// `CLAUDE_CODE_SUBAGENT_MODEL`: the model of Claude's own subagents
    /// (Explore and the like) that name none.
    pub subagents: Option<crate::protocol::agents::AgentModel>,
    /// `--advisor`: the stronger model Claude consults at hard steps.
    pub advisor: Option<crate::protocol::agents::AgentModel>,
}

/// The person's own environment for a session that runs without a sandbox
/// (`docs/specs/person-env.md`). A sandbox keeps its own allowlist and
/// placeholders whatever this says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PersonEnv {
    /// "Hide my environment from agents": the session keeps only the
    /// sandboxes' allowlist. Otherwise it keeps everything but Claude's
    /// own login and Ovra's own variables.
    pub hidden: bool,
    /// The project's keys, each set as its variable to its value: only for
    /// a session no netproxy holds, and none with "Keys only through the
    /// proxy" or a key the person turned off.
    pub keys: Vec<(String, crate::protocol::secrets::SecretValue)>,
}

/// One MCP server of the person's own Claude account
/// ([`AgentRuntime::own_servers`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnServer {
    pub name: String,
    /// Its definition as the account's state file writes it.
    pub definition: serde_json::Value,
    /// Only for this project (`projects["<root>"].mcpServers`).
    pub local: bool,
}

/// One server of the project's `.mcp.json` a session gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectServer {
    pub name: String,
    /// Its definition as `.mcp.json` writes it (`command` and `args`, or
    /// `type` and `url`).
    pub definition: serde_json::Value,
    /// Its tools the person turned off, without `mcp__<server>__`.
    pub tools_off: Vec<String>,
}

/// The installed Claude plugins a session gets other than the person's own
/// settings say (`docs/specs/plugins.md`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionPlugins {
    /// On in their settings, off for this session.
    pub off: Vec<String>,
    /// Off in their settings, on in this project; one that runs code by
    /// itself stays off when the session runs without a sandbox.
    pub on: Vec<String>,
    /// The session gets `on` (a task session); otherwise they stay off
    /// whatever the project's own settings say.
    pub widen: bool,
}

/// The Claude installation and account a plugin call uses.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginAccount {
    /// The executable the person chose, if any.
    pub executable: Option<PathBuf>,
    /// The account's configuration folder; `None` for the default one.
    pub config_dir: Option<PathBuf>,
}

/// What the marketplaces an account knows offer
/// ([`AgentRuntime::market`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketListing {
    pub plugins: Vec<MarketPlugin>,
    /// The marketplaces the account knows, by name, each with its source:
    /// `owner/repo` for GitHub, the URL for git and https, else its kind
    /// and path.
    pub marketplaces: BTreeMap<String, String>,
}

/// One piece of work a running agent left in the background, as its
/// runtime reports it ([`crate::agents::AgentHost::background`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundTask {
    pub id: String,
    pub description: String,
    pub kind: crate::protocol::agents::BackgroundKind,
}

/// An image the person sent with a message, such as a pasted screenshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentImage {
    /// `image/png`, `image/jpeg`, `image/gif` or `image/webp`, as its bytes
    /// show.
    pub media_type: &'static str,
    /// The image in standard base64.
    pub data: String,
}

/// What [`AgentRuntime::resume_command`] continues, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeCommand {
    pub agent: AgentKind,
    /// The agent's own id of the conversation.
    pub id: String,
    pub cwd: PathBuf,
    /// The executable the person chose for the agent, if any.
    pub executable: Option<PathBuf>,
    /// The account's configuration folder; `None` for the default one.
    pub config_dir: Option<PathBuf>,
    /// The project's own agent settings may load in `cwd`.
    pub trusted: bool,
}

/// A program to start: plain data, so the core can pass it around without
/// starting anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    /// Variables to set (`Some`) or remove (`None`); the rest is inherited.
    pub env: Vec<(OsString, Option<OsString>)>,
    pub cwd: PathBuf,
}

/// What one provider's agent keeps of its own in the home folder and needs
/// from Ovra's environment (ADR 0011): the sandboxes give its state back,
/// and the environment allowlists keep its variables. Plain data, one per
/// provider; that provider's runtime supplies it.
#[derive(Debug, PartialEq, Eq)]
pub struct ProviderLists {
    /// What the person calls the agent in messages, such as `Claude`.
    pub name: &'static str,
    /// Its configuration folder right in the home folder (`.claude`),
    /// read-only to a session. An account's own folder is a folder right in
    /// the home folder whose name starts with this one (`.claude-work`).
    pub home_dir: &'static str,
    /// Its state file, which it rewrites: right in the home folder next to
    /// `home_dir`, or inside an account's own folder (`.claude.json`).
    pub state_file: &'static str,
    /// The variable that points it at an account's own folder.
    pub config_var: &'static str,
    /// Folders in the configuration folder it writes during a session. The
    /// person's own sessions read them too, so a sandbox makes them empty
    /// and private to the session where it can. With `layered`, files too:
    /// left out of the layer, so it makes them anew.
    pub private: &'static [&'static str],
    /// Those of `private` a sandbox that cannot make folders private lets
    /// it write in place: not those the person's own sessions run commands
    /// from later.
    pub in_place: &'static [&'static str],
    /// Files in the configuration folder it rewrites.
    pub files: &'static [&'static str],
    /// Whether it writes lock and temporary files right in the
    /// configuration folder (Gemini, Codex): a sandbox then shows that
    /// folder as a private layer over its entries, read-only but for
    /// `files`, where what it adds is lost with the session.
    pub layered: bool,
    /// Those of `files` made empty when missing.
    pub files_made: &'static [&'static str],
    /// The folder in the configuration folder that holds one folder per
    /// work dir, named after its path, which a resume reads: only the
    /// session's own is writable.
    pub projects: &'static str,
    /// In a work dir's folder of `projects`: what later sessions load like
    /// a rules file, read-only.
    pub project_memory: &'static str,
    /// Variables it needs from Ovra's environment, by whole name: where
    /// usage is billed, its gateway and cloud providers, never their keys.
    pub env: &'static [&'static str],
    /// More variables it needs on Windows.
    pub windows_env: &'static [&'static str],
    /// The variable naming the recording Ovra's stand-in for it plays in
    /// e2e and UX runs: a file path, never a secret.
    pub fixture_var: &'static str,
}

/// An agent session's own state, which its sandbox gives back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentState {
    pub lists: &'static ProviderLists,
    /// The account's configuration folder when it has one: the sandbox
    /// gives back this folder instead of the default one and its state
    /// file, and no other account's.
    pub config_dir: Option<PathBuf>,
}

/// What code in a work dir is told about it (`docs/specs/worktree-setup.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkEnv {
    /// `OVRA_PORT`: the first of the work dir's block of ports.
    pub port: u16,
    /// `OVRA_WORKTREE_ROOT`: the work dir's checkout, a worktree or the
    /// main checkout.
    pub worktree_root: PathBuf,
    /// `OVRA_MAIN_ROOT`: the main checkout, named but not readable inside
    /// a sandbox.
    pub main_root: PathBuf,
}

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
