//! The sandbox: profiles and tool runs.

use super::*;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::PathBuf;
use std::time::Duration;

/// What one sandboxed session may touch (`docs/specs/security.md`). The
/// platform adds what only it knows: the agent's own state, the system,
/// temporary files, the protected paths of `ovra-sandbox`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxProfile {
    /// The session's folder, readable and writable.
    pub work_dir: PathBuf,
    /// `work_dir` is readable only, and the sandbox makes nothing in it (a
    /// research session, ADR 0013).
    pub work_dir_read_only: bool,
    /// [`crate::protected::DRAFTS_IN_WORK_DIR`] in `work_dir` is writable
    /// although `.ovra` is protected: a worker's own task copy, where it
    /// builds extension drafts (ADR 0031, amendment 2026-12-06). Protected
    /// names inside it stay read-only.
    pub drafts: bool,
    /// More folders it may read but not write.
    pub read: Vec<PathBuf>,
    /// More folders, or single files, it may write.
    pub write: Vec<PathBuf>,
    /// More folders treated as `work_dir` is: readable, writable and with
    /// the same protected paths (a worker's copies of linked repositories,
    /// `docs/specs/multi-repo.md`). A sandbox that cannot protect them
    /// refuses the profile.
    pub more_work_dirs: Vec<PathBuf>,
    /// Ports inside the sandbox that its helper makes reachable from
    /// outside as `<port>.sock` in the pod's folder (a server pod, ADR 0008).
    pub expose: Vec<u16>,
    /// Ports its helper listens on at `127.0.0.1` inside the sandbox and
    /// forwards to the netproxy with `OVRA-LOCAL <port>` (an agent's
    /// sandbox, for the servers of its work dir).
    pub forward: Vec<u16>,
    pub network: ProfileNetwork,
    /// Whom the sandbox is for, which decides what of the person's own
    /// state it gets back.
    pub kind: ProfileKind,
    /// An agent session's own state, which its sandbox gives back, and the
    /// variables it keeps: set by the runtime of the session's provider.
    /// `None` gives back none; pods and the browser never get any.
    pub agent_state: Option<AgentState>,
    /// The project the work dir belongs to: its package caches are that
    /// project's own copy, shared by all its worktrees
    /// (`docs/specs/worktree-setup.md`).
    pub project: Option<ProjectId>,
    /// `OVRA_PORT`, `OVRA_WORKTREE_ROOT` and `OVRA_MAIN_ROOT`, set on the
    /// sandbox's own line when present.
    pub work_env: Option<WorkEnv>,
    /// What the person let the task use beyond its boundary
    /// (`docs/specs/task-boundary.md`, "Grants"). Unlike `read` and
    /// `write`, never trusted as given: the sandbox refuses a grant of the
    /// home folder, of Ovra's data or in it, or one that holds or is in a
    /// path of [`crate::protected::KEYS_IN_HOME`] (or, written, of
    /// [`crate::protected::RUNS_AS_PERSON_IN_HOME`] or an agent's state),
    /// and keeps every `.git` and protected name in a written one read-only.
    pub grants: Vec<crate::protocol::agents::BoundaryGrant>,
}

/// Where the agent browser finds its netproxy inside its sandbox, as it
/// passes it to Chromium (`--proxy-server=`). A sandbox whose bridge listens
/// elsewhere rewrites that argument (`docs/specs/browser-in-sandbox.md`).
pub const BROWSER_PROXY: &str = "http://127.0.0.1:3128";

/// The variable of a [`ProfileKind::Browser`] line that holds the proxy
/// password the browser answers its bridge's challenge with: a sandbox
/// whose bridge asks for one (macOS, shared loopback) uses it instead of
/// making its own. Random per browser; it never leaves Ovra and that
/// browser.
pub const BROWSER_PROXY_TOKEN: &str = "OVRA_PROXY_TOKEN";

/// Whom a sandbox is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileKind {
    /// An agent session: the agent's settings, login and transcripts come
    /// back, and the variables it needs (`agent_state`).
    Agent,
    /// A server pod (ADR 0008; `expose` names its ports): no agent's
    /// state, no agent or cloud-provider variables.
    Pod,
    /// The agent browser (ADR 0009): its profile folder alone, no agent's
    /// state and none of the home folder's tools and caches.
    Browser,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileNetwork {
    Blocked,
    /// Only through the session's netproxy at `address`.
    Proxy {
        address: String,
        /// The CA bundle the sandbox trusts, if the proxy adds secrets:
        /// the system's and the person's roots plus the session's own CA
        /// (`docs/specs/secrets.md`). The sandbox makes it readable and
        /// points `SSL_CERT_FILE` and the like at it.
        ca_bundle: Option<PathBuf>,
        /// Variables the sandbox sets, each to a key's placeholder
        /// (`docs/specs/secrets-consent.md`): never a value.
        variables: Vec<(String, String)>,
    },
    /// Not limited: no netproxy is wired in.
    Open,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxStatus {
    Available {
        name: String,
        /// What it does not cover, each a short phrase such as `DNS
        /// lookups` (`SandboxReport::gaps`).
        gaps: Vec<String>,
    },
    Unavailable {
        reason: String,
    },
}

/// Runs agent processes inside a sandbox (implemented by the platform
/// crates through `ovra-sandbox`). Wired into the agent runtime, which
/// reports what it did through `AgentHost::sandboxed` in the core.
pub trait Sandbox: Send + Sync + Debug {
    fn status(&self) -> SandboxStatus;
    /// Whether it can hold the agent browser, which runs only in it: a
    /// sandbox the person switched off still does, so their tasks get a
    /// browser whatever their level (`docs/specs/browser-in-sandbox.md`).
    /// `wrap` takes a [`ProfileKind::Browser`] profile then.
    fn browser_status(&self) -> SandboxStatus {
        self.status()
    }
    /// The command line that runs `line` inside `profile`. Starts nothing.
    fn wrap(&self, profile: &SandboxProfile, line: CommandLine) -> Result<CommandLine>;
    /// Whether [`Sandbox::wrap`] can hold one POSIX shell command
    /// (`/bin/sh -c`) of an agent that runs outside the sandbox
    /// (`docs/specs/task-boundary.md`).
    fn contains_shell_commands(&self) -> bool {
        false
    }
    /// The command line that runs a language server's `line` inside
    /// `profile` (ADR 0007). Starts nothing. A sandbox that cannot do this
    /// yet answers `unavailable`, and the server does not start.
    fn wrap_server(&self, profile: &ServerProfile, line: CommandLine) -> Result<CommandLine> {
        let _ = (profile, line);
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this sandbox cannot run language servers yet",
        ))
    }
    /// The command line that runs an extension's background `line` inside
    /// `profile` (`docs/specs/extensions.md`, "Background extensions").
    /// Starts nothing. A sandbox that cannot hold one answers
    /// `unavailable`, and [`Sandbox::wraps_ext`] says so beforehand.
    fn wrap_ext(&self, profile: &ExtProfile, line: CommandLine) -> Result<CommandLine> {
        let _ = (profile, line);
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this sandbox cannot run an extension's background command yet",
        ))
    }
    /// Whether [`Sandbox::wrap_ext`] works here now.
    fn wraps_ext(&self) -> bool {
        false
    }
    /// Whether agents in this sandbox keep their login in a file of their
    /// configuration folder, out of the keychain's reach, and so sign in
    /// through [`Sandbox::wrap_sign_in`] (`docs/specs/sandbox-sign-in.md`).
    fn login_in_file(&self) -> bool {
        false
    }
    /// The command line that runs an agent's own sign-in `line` (`claude
    /// auth login`) in the sign-in profile: the agent profile of `state`
    /// for an empty work dir the sandbox chooses, plus a listener on
    /// loopback for the browser's answer and opening the browser, with
    /// `network`. Starts nothing; only the person's own action runs it. A
    /// sandbox that has none answers `unavailable`.
    fn wrap_sign_in(
        &self,
        state: AgentState,
        network: ProfileNetwork,
        line: CommandLine,
    ) -> Result<CommandLine> {
        let _ = (state, network, line);
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this sandbox has no sign-in of its own",
        ))
    }
    /// Whether the person turned this sandbox on, where they can switch it
    /// (`docs/specs/sandbox-switch.md`); `None`: no switch, it is on
    /// wherever it works.
    fn switch(&self) -> Option<bool> {
        None
    }
    /// Turns the sandbox on or off for sessions started from now on: only
    /// the person's own action. A sandbox without a switch answers
    /// `unavailable`.
    fn set_on(&self, on: bool) -> Result<()> {
        let _ = on;
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this sandbox cannot be switched off",
        ))
    }
}

/// What one language server may touch (ADR 0007, `docs/specs/lsp.md`).
/// Unlike an agent, a server never writes the project. The platform adds
/// what it adds for agents except the agent's own state: the system,
/// toolchains, the user's package caches (read-only), temporary files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerProfile {
    /// The project root: readable, never writable.
    pub project: PathBuf,
    /// The server's own folder for caches and build output, writable.
    pub cache_dir: PathBuf,
    /// More folders it may read.
    pub read: Vec<PathBuf>,
    /// Files and folders in `project` it never reads, not even through a
    /// link: the project's secrets (`.env`, keys), for a program whose
    /// output Ovra may save into a file (formatters, linters, extensions'
    /// language servers). Each sandbox covers those that exist, or
    /// refuses the profile.
    pub hide: Vec<PathBuf>,
    pub network: ProfileNetwork,
}

/// What one background run of an extension may touch
/// (`docs/specs/extensions.md`, "Background extensions"): no project and
/// nothing of the home folder. The platform adds the system's libraries
/// and private temporary folders.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtProfile {
    /// The extension's folder in Ovra's data folder, readable only.
    pub folder: PathBuf,
    /// The interpreter's install folders, readable only. The sandbox
    /// refuses one that holds the home folder or Ovra's data, or holds or
    /// is in a path of [`crate::protected::KEYS_IN_HOME`] or an agent's
    /// state.
    pub read: Vec<PathBuf>,
    /// Its own data folder, the only writable one: its home and its
    /// temporary files. Outside the extension's folder, so what it writes
    /// never changes the hash Ovra checks.
    pub data_dir: PathBuf,
    /// Every project's root: made empty where the system's folders would
    /// show one.
    pub hide: Vec<PathBuf>,
    /// `Blocked`, or `Proxy` to its own netproxy, which adds no secrets:
    /// no CA bundle and no variables.
    pub network: ProfileNetwork,
}

/// What the core asks a `LanguageServers` service to start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerSpec {
    /// The project, so the service keeps caches per project.
    pub project: ProjectId,
    /// The project root, absolute: the server's working folder.
    pub root: PathBuf,
    /// The editor's language id (`rust`, `typescript`, ...).
    pub language: String,
    /// The servers extensions on in the project name for the language,
    /// tried after Ovra's own.
    pub extra: Vec<ExtServer>,
}

/// A language server an extension names (`docs/specs/extensions.md`,
/// level 2). Unlike Ovra's own, it runs without a sandbox only when
/// `unsandboxed` says the person allowed it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtServer {
    /// The extension's id.
    pub ext: String,
    /// Its place in the extension's `languages`, which names its cache
    /// folder.
    pub index: usize,
    pub language: String,
    pub files: Vec<String>,
    pub server: crate::ext::manifest::Server,
    /// Whether it may run without a sandbox when there is none: the
    /// person turned on "Run without the sandbox" for its extension. A
    /// sandbox, when there is one, is always used.
    pub unsandboxed: bool,
}

/// A server that started.
#[derive(Debug)]
pub struct StartedServer {
    pub process: Box<dyn RunningServer>,
    /// The server's name, such as `rust-analyzer`.
    pub name: String,
    /// The sandbox it runs in; `None` when it runs unsandboxed.
    pub sandbox: Option<String>,
    /// The extension that named it; `None` for Ovra's own.
    pub ext: Option<String>,
}

/// The most a formatter or linter may write; the rest is dropped.
pub const MAX_TOOL_OUTPUT: usize = 4 << 20;

/// One run of a formatter or linter (`docs/specs/extensions.md`, level 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolRun {
    pub project: ProjectId,
    /// The project root, absolute: its working folder, never writable.
    pub root: PathBuf,
    /// Its cache folder's name in the project's: `<extension
    /// id>.<formatter|linter><index>`.
    pub cache: String,
    /// A bare name, found on the absolute entries of `PATH`.
    pub program: String,
    /// With `${file}` replaced.
    pub args: Vec<String>,
    /// What it reads on stdin: the file's text.
    pub input: String,
    /// When it is cut off.
    pub timeout: Duration,
    /// Whether it may run without a sandbox when there is none: Ovra's
    /// own tools, or an extension's whose "Run without the sandbox" the
    /// person turned on. The service refuses to run it unsandboxed
    /// otherwise; a sandbox, when there is one, is always used.
    pub unsandboxed: bool,
}

/// What a formatter or linter wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolOutput {
    /// Its stdout, at most [`MAX_TOOL_OUTPUT`] bytes.
    pub stdout: Vec<u8>,
    /// Whether it wrote more, which was dropped.
    pub cut: bool,
    /// Whether it exited with status 0.
    pub success: bool,
}

/// When a background run is cut off.
pub const BACKGROUND_TIMEOUT: Duration = Duration::from_secs(10);

/// One run of an extension's background command
/// (`docs/specs/extensions.md`, "Background extensions"):
/// `interpreter entry`, the events as one JSON list on stdin, output
/// ignored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackgroundJob {
    /// The extension's id.
    pub ext: String,
    /// Its folder in Ovra's data folder: `<data>/extensions/<id>`.
    pub folder: PathBuf,
    /// Its own data folder, `<data>/ext-data/<id>`, made when missing: its
    /// `HOME`, with its temporary folder inside.
    pub data_dir: PathBuf,
    /// A bare name, found on the absolute entries of `PATH`; a batch file
    /// is refused.
    pub interpreter: String,
    /// A file in `folder`, checked with the manifest.
    pub entry: String,
    /// What it reads on stdin.
    pub input: Vec<u8>,
    /// Its own netproxy, which allows only the hosts the person accepted;
    /// `None`: no network. Only a sandbox can hold it to that.
    pub proxy: Option<NetStarted>,
    /// Folders the interpreter's install folders must not be in: every
    /// project's root and Ovra's data folder.
    pub avoid: Vec<PathBuf>,
    /// Whether it may run without a sandbox where none can hold it: the
    /// person turned on "Run without the sandbox". A sandbox that can,
    /// is always used.
    pub unsandboxed: bool,
}

/// One running language server.
pub trait RunningServer: Send + Sync + Debug {
    /// Writes one message to the server.
    fn send(&self, message: serde_json::Value) -> Result<()>;
    /// Kills the server if it still runs; `ServerHost::exited` follows.
    /// The core asks it to shut down politely first.
    fn stop(&self);
}
