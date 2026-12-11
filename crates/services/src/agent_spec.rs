//! What a runtime needs to start an agent: its spec, command line and
//! environment.

use super::*;
use crate::protocol::agents::{AgentKind, SessionId, SessionMode};
use crate::protocol::catalog::MarketPlugin;
use crate::protocol::levels::Level;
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
    /// (ADR 0038, amendments 2026-12-10 and 2026-12-11): the agent reads
    /// them, but its own file tools ask before changing them, whatever the
    /// level or the person's settings. A runtime that cannot ask leaves the
    /// core's check alone.
    pub walled: Vec<PathBuf>,
    /// Folders the agent's own file tools never read or change, whatever
    /// its settings: the projects of groups behind Home's own wall, as Home
    /// answers without a hook (ADR 0038). Only Claude's runtime is given
    /// any.
    pub hidden: Vec<PathBuf>,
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
    /// Ovra's tools of `tools` that Claude's own check lets by, as Claude
    /// names them (`mcp__ovra__<tool>`): those that only read Ovra's state
    /// or talk to the person, which Ovra decides by role, and those the
    /// person always allowed in the project (ADR 0032, amendment
    /// 2026-12-11). A runtime passes them as Claude's allow rules.
    pub allowed_tools: Vec<String>,
    /// Whether the project's own agent configuration may load: the user
    /// trusts the project and it has not changed since. Otherwise only the
    /// user's own settings load.
    pub trusted: bool,
    /// The agent's own id of a conversation to continue, as the runtime
    /// reported it through `AgentHost::agent_session`; `None` starts anew.
    pub resume: Option<String>,
    /// With `resume`: continue a copy of that conversation (a fork) that
    /// keeps it only up to this reply, as a go-back left it
    /// (`docs/specs/rewind.md`): set only from a point the runtime reported
    /// (`AgentMessage::TurnEnd`).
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
    /// A research session without the web (`SessionInfo::no_web`).
    pub no_web: bool,
    /// The model, effort and context to ask for (`SessionInfo::model`,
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
/// (`AgentRuntime::own_servers`).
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
/// (`AgentRuntime::market`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MarketListing {
    pub plugins: Vec<MarketPlugin>,
    /// The marketplaces the account knows, by name, each with its source:
    /// `owner/repo` for GitHub, the URL for git and https, else its kind
    /// and path.
    pub marketplaces: BTreeMap<String, String>,
}

/// One piece of work a running agent left in the background, as its
/// runtime reports it (`crate::agents::AgentHost::background`).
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

/// What `AgentRuntime::resume_command` continues, and where.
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

/// Which IDE tools a session gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRole {
    Coordinator,
    Worker,
}
