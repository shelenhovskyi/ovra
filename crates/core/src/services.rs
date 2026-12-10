//! Seams between the core and the outside world. Each trait has a real
//! implementation in its own crate and a fake in [`crate::fakes`].

use crate::protocol::remote::{Device, Pairing, RemoteStatus};
use crate::protocol::ssh::{PreparedHost, RemoteHost};
use crate::ssh::{DaemonPath, Destination, HostId, MachineName};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fmt::Debug;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::broadcast;

pub use crate::agents::{AgentHost, BeforeTool, ToolRequest};
pub use crate::lsp::ServerHost;
use crate::path::RelPath;
use crate::protocol::agents::{
    Activity, AgentKind, AgentMessage, AgentSettings, AgentSetup, ContextBreakdown, PlanWindow,
    ProjectAgentConfig, ProviderInfo, SessionId, SessionInfo, SessionMode, SetupState, ToolCall,
};
use crate::protocol::audit::{AuditEntry, AuditEvent, AuditRange};
use crate::protocol::browser::{
    BrowserRefusal, FrameMetadata, InputEvent, MouseButton, PageId, PageInfo, Pick,
};
use crate::protocol::catalog::{MarketPlugin, Plugin, ServerPins};
use crate::protocol::db::{DbRows, DbSchema};
use crate::protocol::desktop::{DesktopAppId, DesktopKind};
use crate::protocol::fs::{DirListing, FileContent, FileList};
use crate::protocol::git::{
    Blame, BranchInfo, CommitFile, CommitInfo, Committed, FileDiff, GitFileText, GitRev, Hunk,
    Pulled, RepoStatus,
};
use crate::protocol::levels::Level;
use crate::protocol::lsp::KnownServer;
use crate::protocol::netproxy::{AllowedHost, Allowlist, NetproxyEvent};
use crate::protocol::orchestration::DiskUsage;
use crate::protocol::policy::Policy;
use crate::protocol::pr::{GhStatus, Issue, IssueSummary, PrCheck, PrDraft, PrInfo, PrStatus};
use crate::protocol::projects::{
    CloneId, FolderListing, Groups, Project, ProjectId, ProjectState, ProjectStatePatch,
};
use crate::protocol::resources::{SystemLoad, Usage};
use crate::protocol::review::ChangeKind;
use crate::protocol::search::{SearchId, SearchQuery};
use crate::protocol::secrets::{SecretInfo, SecretStoreStatus, SecretValue};
use crate::protocol::servers::{ServerId, ServerReady, ServerStatus};
use crate::protocol::simulator::{
    DeviceId, SavedAppData, SimCrash, SimFound, SimFrame, SimInput, SimLogLine, SimLogQuery,
    SimLogs, SimProfile, SimProfileQuery, SimScreen, SimSetting, SimTree,
};
use crate::protocol::terminals::{TermSize, TerminalCommand, TerminalId};
use crate::protocol::tunnels::TunnelId;
use crate::protocol::{ErrorCode, Event, ProtocolError};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Told an answer so far, each time its text grows or the tool call it
/// runs changes ([`AgentRuntime::answer_streaming`]).
pub type Partial = Box<dyn Fn(Progress<'_>) + Send + Sync>;

/// An answer so far ([`Partial`]): the text of the message being written
/// and the tool call running now, if one is (an answer that acts reads,
/// searches and runs between its messages).
#[derive(Debug, Clone, Copy)]
pub struct Progress<'a> {
    pub text: &'a str,
    pub doing: Option<&'a Activity>,
}

/// An answer in a kept conversation ([`AgentRuntime::converse`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conversed {
    pub text: String,
    /// The conversation to go on with; `None` when it was not kept.
    pub conversation: Option<String>,
    /// How many tokens of context the turn read, cached or not.
    pub context_tokens: u64,
}
pub type Result<T> = std::result::Result<T, ProtocolError>;

/// Lets services push events to every connected front end.
#[derive(Debug, Clone)]
pub struct EventSink(pub(crate) broadcast::Sender<Event>);

impl EventSink {
    /// Pushes an event. Having no subscribers is fine.
    pub fn emit(&self, event: impl Into<Event>) {
        let _ = self.0.send(event.into());
    }

    /// Events not yet received by every subscriber. A service that can wait
    /// (terminal output) holds back while this is high, so that subscribers
    /// do not fall behind and miss events.
    pub fn backlog(&self) -> usize {
        self.0.len()
    }
}

/// The list of projects, persisted across restarts (implemented by `ovra-store`).
pub trait ProjectStore: Send + Sync + Debug {
    /// All projects, most recently opened first.
    fn list(&self) -> Result<Vec<Project>>;
    /// Adds a project for an absolute folder path, or returns the existing one.
    fn add(&self, root: &Path) -> Result<Project>;
    /// Forgets a project. `not_found` if it does not exist.
    fn remove(&self, id: &ProjectId) -> Result<()>;
    /// `not_found` if it does not exist.
    fn get(&self, id: &ProjectId) -> Result<Project>;
    /// Records that the project was opened now and returns it.
    fn touch(&self, id: &ProjectId) -> Result<Project>;
    /// The saved state, or the default if none was saved. `not_found` if the
    /// project does not exist. Removing a project removes its state.
    fn state(&self, id: &ProjectId) -> Result<ProjectState>;
    /// Writes the fields present in `patch` atomically, keeping the others.
    /// Paths are already validated.
    fn update_state(&self, id: &ProjectId, patch: ProjectStatePatch) -> Result<()>;
    /// Records what the user trusted (`None`: stops trusting) and returns
    /// the project.
    fn set_trusted(&self, id: &ProjectId, trusted: Option<ProjectAgentConfig>) -> Result<Project>;
    /// What the user trusted, if they trust the project.
    fn trusted_config(&self, id: &ProjectId) -> Result<Option<ProjectAgentConfig>>;
    /// The agent settings, or the defaults if none were saved.
    fn agent_settings(&self) -> Result<AgentSettings>;
    fn set_agent_settings(&self, settings: AgentSettings) -> Result<()>;
    /// The project's policy (`docs/specs/security.md`); empty if none was set.
    fn policy(&self, id: &ProjectId) -> Result<Policy>;
    fn set_policy(&self, id: &ProjectId, policy: &Policy) -> Result<()>;
    /// The hosts the project's sessions may reach besides the netproxy's
    /// base list; empty if none were set. Hosts are already normalized.
    fn allowlist(&self, id: &ProjectId) -> Result<Allowlist>;
    fn set_allowlist(&self, id: &ProjectId, allowlist: &Allowlist) -> Result<()>;
    /// The servers of the project's `.mcp.json` the person turned on
    /// (`docs/specs/project-mcp.md`); none if they turned none on.
    fn servers(&self, id: &ProjectId) -> Result<ServerPins>;
    fn set_servers(&self, id: &ProjectId, servers: &ServerPins) -> Result<()>;
    /// The groups as last kept (ADR 0038); none if none were kept. They may
    /// name projects since removed: the core leaves those out.
    fn groups(&self) -> Result<Groups>;
    fn set_groups(&self, groups: &Groups) -> Result<()>;
    /// Sets the project's display name and returns it. The name is
    /// already checked.
    fn rename(&self, id: &ProjectId, name: &str) -> Result<Project>;
    /// Points the project at the folder `root` (as `add` resolves it) and
    /// returns it; `bad_request` when that is another project's folder.
    fn relocate(&self, id: &ProjectId, root: &Path) -> Result<Project>;
}

/// File access, `.gitignore` handling, git status and watching
/// (implemented by `ovra-fs-index`). Paths are already validated.
pub trait FsService: Send + Sync + Debug {
    fn list_dir(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<DirListing>>;
    fn read_file(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<FileContent>>;
    /// Up to `max` bytes of a file from byte `offset` on, and the file's size.
    fn read_part(
        &self,
        root: PathBuf,
        path: RelPath,
        offset: u64,
        max: u64,
    ) -> BoxFuture<'_, Result<(Vec<u8>, u64)>>;
    /// A page of the project's non-ignored files; `limit` is already capped.
    fn list_files(&self, root: PathBuf, offset: u32, limit: u32)
    -> BoxFuture<'_, Result<FileList>>;
    /// Returns the new modification time in Unix milliseconds.
    fn write_file(
        &self,
        root: PathBuf,
        path: RelPath,
        text: String,
        expected_mtime_ms: Option<u64>,
    ) -> BoxFuture<'_, Result<u64>>;
    /// `fs.create`: an empty file or directory, with missing parents.
    /// Fails with `conflict` if `path` exists.
    fn create(&self, root: PathBuf, path: RelPath, dir: bool) -> BoxFuture<'_, Result<()>>;
    /// A new file holding `bytes`, with missing parents (`context.attach`).
    /// Fails with `conflict` if `path` exists; never follows a link at
    /// `path` or out of `root`.
    fn create_file(
        &self,
        root: PathBuf,
        path: RelPath,
        bytes: Vec<u8>,
    ) -> BoxFuture<'_, Result<()>>;
    /// `fs.rename`: moves `from` to `to` (which must not exist), creating
    /// missing parents. Neither may resolve outside `root` through a
    /// symlinked parent; `from` itself is moved as a link.
    fn rename(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>>;
    /// `fs.copy`: copies a file or tree to `to` (which must not exist);
    /// symlinks are copied as links.
    fn copy(&self, root: PathBuf, from: RelPath, to: RelPath) -> BoxFuture<'_, Result<()>>;
    /// `fs.trash`: moves each path to the system trash, in order.
    fn trash(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    /// Starts searching the contents of the files `list_files` lists and
    /// returns at once. Results go to `sink` as `search.results` events,
    /// then one `search.done`. Fails with `bad_request`, emitting nothing,
    /// for a query it cannot run (an invalid regex or glob). The pattern is
    /// already checked to be non-empty.
    fn search(
        &self,
        id: SearchId,
        root: PathBuf,
        query: SearchQuery,
        sink: EventSink,
        cancel: SearchCancel,
    ) -> Result<()>;
    /// Starts emitting `fs.changed` / `fs.git_changed` for a project.
    fn watch(&self, project: ProjectId, root: PathBuf, sink: EventSink) -> Result<()>;
    fn unwatch(&self, project: &ProjectId);
    /// `projects.folders`: the folders in the absolute `path`, or in the
    /// home folder when it is `None`; no hidden ones.
    fn list_folders(&self, path: Option<PathBuf>) -> BoxFuture<'_, Result<FolderListing>>;
    /// `projects.create`: makes the empty folder `name` (one plain name,
    /// checked by the core) inside the existing folder `parent`; answers
    /// its full path. `conflict` when something by that name is there.
    fn create_folder(&self, parent: PathBuf, name: String) -> BoxFuture<'_, Result<PathBuf>>;
    /// Whether every one of `paths`, followed through links, stays inside
    /// `root` (for one that does not exist yet: its deepest existing
    /// folder). Quiet calls without a sandbox ask when it does not
    /// (`docs/specs/unsandboxed-rules.md`).
    fn stay_inside(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<bool>>;
    /// Where the absolute `path` (`~/` for the home folder) leads, followed
    /// through every link, and what is there: for a link
    /// outside every project that the person pressed. `not_found` when
    /// nothing is there.
    fn real_path(&self, path: String) -> BoxFuture<'_, Result<RealPath>>;
}

/// What [`FsService::real_path`] finds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RealPath {
    /// Absolute, with no link left in it.
    pub path: PathBuf,
    pub folder: bool,
    /// A regular file: not a folder, device, pipe or socket.
    pub file: bool,
}

/// Set by the core when a client cancels a search; the search stops soon
/// after. Clones share the flag.
#[derive(Debug, Clone, Default)]
pub struct SearchCancel(Arc<AtomicBool>);

impl SearchCancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Whether no clone is left but this one: the search ended.
    pub(crate) fn is_alone(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

/// Hands files to other applications (implemented by `ovra-opener`).
pub trait Opener: Send + Sync + Debug {
    /// Opens the file `path` under `root` in the user's external editor, at
    /// `line` when supported. Symlinks are resolved first, and a file that
    /// resolves outside `root` is refused (`Forbidden`), so a symlink in a
    /// project cannot hand an outside file to the editor. This does not
    /// stop the system's default handler from running a program that is
    /// inside the project.
    fn open_in_editor(&self, root: &Path, path: &RelPath, line: Option<u32>) -> Result<()>;
    /// Opens a web page in the system browser. The core passes only
    /// `http://` and `https://` URLs.
    fn open_url(&self, url: &str) -> Result<()>;
    /// Shows `path` under `root` in the system file manager. Like
    /// [`Opener::open_in_editor`], a path that resolves outside `root` is
    /// refused.
    fn reveal(&self, root: &Path, path: &RelPath) -> Result<()>;
    /// Opens the file `path` under `root` in the system's default app for
    /// its type, skipping `$VISUAL` and `$EDITOR`. Refused like
    /// [`Opener::open_in_editor`] outside `root`, and refused (`Forbidden`)
    /// for a file the default app would run as a program.
    fn open_default(&self, root: &Path, path: &RelPath) -> Result<()>;
    /// Opens the file `path` under `root` in `app`, an absolute path to an
    /// application the person picked. Refused like [`Opener::open_default`];
    /// `Unavailable` where the platform has no way to name the app.
    fn open_with(&self, root: &Path, path: &RelPath, app: &Path) -> Result<()>;
}

/// Phone access over the LAN (ADR 0014; implemented by `ovra-remote`): a
/// listener on one private address that serves paired phones through
/// [`crate::Core::connect_phone`].
pub trait RemoteAccess: Send + Sync + Debug {
    fn status(&self) -> Result<RemoteStatus>;
    /// Starts listening on `address` (one of `RemoteStatus::addresses`;
    /// the first when `None`) and keeps it on across restarts. The service
    /// keeps `core` to serve phones until it is disabled.
    fn enable(&self, core: crate::Core, address: Option<String>) -> Result<RemoteStatus>;
    /// Stops listening and closes every phone's connection.
    fn disable(&self) -> Result<RemoteStatus>;
    /// Opens a pairing window for one phone; `Conflict` while off.
    fn start_pairing(&self) -> Result<Pairing>;
    /// The person's answer to a `remote.pairing_request`.
    fn answer_pairing(&self, id: &str, allow: bool) -> Result<()>;
    fn devices(&self) -> Result<Vec<Device>>;
    /// Forgets a phone and closes its connections.
    fn forget(&self, device: &str) -> Result<()>;
}

/// The remote machines this computer reaches over the person's own SSH
/// (ADR 0016; implemented by `ovra-ssh`). The core checks every value
/// before it gets here.
pub trait RemoteHosts: Send + Sync + Debug {
    fn list(&self) -> Result<Vec<RemoteHost>>;
    /// What `ssh -G` resolves for `destination` and the keys the person's
    /// own `known_hosts` has for it. Never accepts a key and never runs
    /// `ssh-keyscan`. Runs the person's tools, so it does not block.
    fn prepare<'a>(&'a self, destination: &'a Destination) -> BoxFuture<'a, Result<PreparedHost>>;
    /// Pins exactly `fingerprints`; `Conflict` when the person's
    /// `known_hosts` no longer has each of them for `destination`.
    fn add<'a>(
        &'a self,
        name: &'a MachineName,
        destination: &'a Destination,
        daemon: &'a DaemonPath,
        fingerprints: &'a [String],
    ) -> BoxFuture<'a, Result<RemoteHost>>;
    fn remove(&self, id: &HostId) -> Result<()>;
    fn rename(&self, id: &HostId, name: &MachineName) -> Result<RemoteHost>;
}

/// Keeps the computer from sleeping while it is idle (implemented by
/// `ovra-power`). Only idle system sleep is held off: the display may
/// sleep, and the OS releases the hold when the process ends.
pub trait KeepAwake: Send + Sync + Debug {
    /// Holds (`true`) or releases (`false`) the hold. Asking for the state
    /// it is already in does nothing.
    fn set_awake(&self, awake: bool) -> Result<()>;
}

/// Crash report files (implemented by `ovra-store`, which also writes
/// panics into them): what Ovra's last run left when it quit unexpectedly,
/// and this run's file for errors the window reports. Nothing leaves the
/// computer.
pub trait CrashReports: Send + Sync + Debug {
    /// The last run's report, when it quit unexpectedly and left one.
    fn last(&self) -> Option<crate::protocol::info::CrashReport>;
    /// Whether Ovra quit twice in a row while opening, so this run starts
    /// without extensions and without bringing back editor tabs.
    fn safe_start(&self) -> bool;
    /// Adds `entry`, already without secrets, to this run's report.
    fn add(&self, entry: &str);
}

/// Quiet daily copies of Ovra's database (implemented by `ovra-store`),
/// in `<data dir>/backups`, the newest seven kept. Blocking: the core calls
/// it on a blocking thread.
pub trait Backups: Send + Sync + Debug {
    /// When the newest copy was made (milliseconds since the epoch).
    fn last_backup_ms(&self) -> Result<Option<u64>>;
    /// Copies the database now, consistently while it is in use, and drops
    /// all but the newest seven copies; when it was made.
    fn back_up(&self) -> Result<u64>;
    /// Writes an export of everything (`docs/specs/export-import.md`) to
    /// `<data dir>/exports`: the database, `ui` and a manifest naming
    /// `version`. The file's name.
    fn export(&self, ui: &BTreeMap<String, String>, version: &str) -> Result<String>;
    /// Keeps `bytes`, an export file, in `<data dir>/imports`; its name.
    fn receive(&self, bytes: &[u8]) -> Result<String>;
    /// Adds what the kept export `name` holds and the database lacks,
    /// changing nothing it has. Agent settings and groups are only read:
    /// the core merges them.
    fn import(&self, name: &str) -> Result<ImportedData>;
}

/// What [`Backups::import`] brought in.
#[derive(Debug, Clone, Default)]
pub struct ImportedData {
    /// The projects added: untrusted, without policy, allowlist or servers.
    pub added: Vec<ProjectId>,
    /// Of them, those whose folder is not on this computer.
    pub missing: Vec<ProjectId>,
    /// The export's agent settings, if it kept any.
    pub agents: Option<AgentSettings>,
    /// The export's groups, if it kept any.
    pub groups: Option<Groups>,
    /// The UI's preferences from the export.
    pub ui: BTreeMap<String, String>,
}

/// Whether the computer runs on battery now (implemented by `ovra-power`),
/// so fewer agents start then when the person asked for that
/// (`docs/specs/computer-limits.md`). Blocking: the core reads it on a
/// blocking thread, about once a minute while the setting is on, and
/// finds changes by comparing readings.
pub trait PowerSource: Send + Sync + Debug {
    /// `true` on battery; `false` on mains power, on a computer without a
    /// battery, or where it cannot be told.
    fn on_battery(&self) -> bool;
}

/// What a computer can do by itself (`ondevice.*`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OnDeviceCan {
    /// Speech to text, with the microphone.
    pub dictation: bool,
    /// A small model of its own for text.
    pub model: bool,
}

/// What [`OnDevice::name_task`] asks the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NameAsk {
    pub instructions: String,
    pub prompt: String,
    pub kinds: Vec<String>,
}

/// What it answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedTask {
    pub name: String,
    pub kind: String,
}

/// Dictation and a small text model that run on the computer itself,
/// offline and free (implemented by `ovra-ondevice`; macOS 26 only today,
/// `docs/specs/on-device.md`).
pub trait OnDevice: Send + Sync + Debug {
    /// What this computer can do. The first call may take a moment; later
    /// ones answer from what it found.
    fn can(&self) -> BoxFuture<'_, OnDeviceCan>;
    /// A task's name and kind from the model, told `ask.instructions`
    /// and given `ask.prompt`; the kind is always one of `ask.kinds`
    /// (guided generation). `unavailable` where there is none, or for a
    /// language it lacks.
    fn name_task(&self, ask: NameAsk) -> BoxFuture<'_, Result<NamedTask>>;
    /// Starts listening to the microphone; emits `ondevice.heard` as words
    /// come and `ondevice.stopped` once it ends, through `sink`. Ends a
    /// listening already going. `Ok` once it listens.
    fn listen(&self, sink: EventSink) -> BoxFuture<'_, Result<()>>;
    /// Stops listening; the last words and `ondevice.stopped` still come.
    /// Not listening, does nothing.
    fn stop(&self);
}

/// A file Ovra fetches when it is first needed, pinned by its hash:
/// a language grammar named in `languages/downloads.json`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct Pinned {
    /// SHA-256 of the file, lowercase hex.
    pub sha256: String,
    /// Its exact length in bytes.
    pub size: u64,
    /// Where it can be fetched, tried in order; each serves the same bytes.
    pub urls: Vec<String>,
}

/// Files fetched on first use and kept in Ovra's data folder (implemented
/// by `ovra-ext-host`). Blocking: the core calls it on a blocking thread
/// and checks the hash of what it returns again.
pub trait PinnedFiles: Send + Sync + Debug {
    /// The bytes of `pin`: the kept copy when it still matches, otherwise
    /// the first of its `urls` that serves exactly those bytes, kept for
    /// next time. Never returns bytes that do not match the pin.
    fn get(&self, pin: &Pinned) -> Result<Vec<u8>>;
}

/// An extension's folder as read (ADR 0031): its manifest and a hash of
/// its files (`files` of them, `bytes` in all).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtFolder {
    pub manifest: crate::ext::Manifest,
    /// SHA-256 over every file's path and bytes, in path order.
    pub hash: String,
    pub files: usize,
    pub bytes: u64,
}

/// One folder in Ovra's extensions folder: what it holds now, or why it
/// cannot be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtListed {
    /// The folder's name, which is the id of the extension it holds.
    pub id: String,
    pub read: std::result::Result<ExtFolder, String>,
}

/// Extensions copied into Ovra's data folder (implemented by
/// `ovra-ext-host`; `docs/specs/extensions.md`). Every read refuses links,
/// special files and folders over the limits; nothing here runs anything.
pub trait Extensions: Send + Sync + Debug {
    /// Reads the manifest and hashes the files of `folder` without copying.
    fn inspect(&self, folder: &Path) -> Result<ExtFolder>;
    /// [`Extensions::inspect`] for an agent's draft: `folder` must be
    /// inside `root` (an agent's own folder), with no link on the way from
    /// `root` to it, so a draft never names a folder elsewhere.
    fn inspect_draft(&self, root: &Path, folder: &Path) -> Result<ExtFolder>;
    /// Copies `folder` in through a staging folder and puts it in place in
    /// one step, replacing the extension with its id. Refused unless the
    /// copy's hash is `expect`, the hash the person saw.
    fn add(&self, folder: &Path, expect: &str) -> Result<ExtFolder>;
    /// What is in Ovra's extensions folder now.
    fn list(&self) -> Vec<ExtListed>;
    /// Moves the extension aside until Ovra starts again.
    fn remove(&self, id: &str) -> Result<()>;
    /// Puts back an extension [`Extensions::remove`] moved aside.
    fn undo_remove(&self, id: &str) -> Result<()>;
    /// The person's choices, kept beside the extensions.
    fn accepted(&self) -> Result<crate::ext::Accepted>;
    fn set_accepted(&self, accepted: &crate::ext::Accepted) -> Result<()>;
    /// The bytes of the file at `path` in extension `id`'s folder, for its
    /// screen (level 4). Refused when the file, or a folder on the way to
    /// it, is a link or anything but a plain file or folder.
    fn read_file(&self, id: &str, path: &RelPath) -> Result<Vec<u8>>;
    /// The bytes of the plain file `path` in `folder`, which is `root` or
    /// inside it with no link on the way from it: no link on the way to the
    /// file or at its end, opened without following any, so a link swapped
    /// in after a check is never read (a draft's script, a Python tool's
    /// `read_file`).
    fn read_plain(&self, root: &Path, folder: &Path, path: &RelPath) -> Result<Vec<u8>>;
    /// The entries of folder `path` in `root`, each folder on the way
    /// opened following no link; a link among the entries is listed as one.
    fn list_plain(
        &self,
        root: &Path,
        path: &RelPath,
    ) -> Result<Vec<(String, crate::protocol::fs::EntryKind)>>;
}

/// The iOS Simulator for the side panel (implemented by `ovra-simulator`
/// with the person's `xcrun` and AXe; ADR 0023): the person's Simulator tab
/// and, through `Core::simulator_*`, workers' `simulator_*` tools.
pub trait Simulators: Send + Sync + Debug {
    /// What this computer has. A computer without Xcode answers
    /// `available: false`, not an error.
    fn find(&self) -> BoxFuture<'_, Result<SimFound>>;
    /// Starts the simulator without a window; one already running is fine.
    fn boot<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>>;
    /// Shuts the simulator down; one not running is fine.
    fn shutdown<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>>;
    /// What the simulator's own data takes on disk; `None` where unknown.
    fn data_bytes<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<Option<u64>>> {
        let _ = device;
        Box::pin(async { Ok(None) })
    }
    /// Erases the simulator, which must not run: apps, data and sign-ins
    /// go, as on a new one.
    fn erase<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        let _ = device;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "simulators cannot be erased here",
            ))
        })
    }
    /// The running simulator's screen as a PNG.
    fn screen<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>>;
    /// The Simulator tab's next frame (`simulator.frame`): one newer than
    /// `after` from a stream kept while frames are asked for, or, where
    /// there is none, a screenshot with `seq` 0.
    fn frame<'a>(&'a self, device: &'a DeviceId, after: u64) -> BoxFuture<'a, Result<SimFrame>> {
        let _ = after;
        Box::pin(async move { self.screen(device).await.map(SimFrame::from) })
    }
    /// Shows the running simulator in Xcode's Simulator window.
    fn window<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>>;
    /// A checked [`SimInput`] (`SimInput::check`); fails when AXe is missing.
    fn input<'a>(&'a self, device: &'a DeviceId, input: &'a SimInput) -> BoxFuture<'a, Result<()>>;
    /// Installs AXe with the person's Homebrew and checks that it starts;
    /// fails without Homebrew, saying why.
    fn install_axe(&self) -> BoxFuture<'_, Result<()>>;
    /// Installs the app bundle `app` (a `.app` folder, relative to `root`)
    /// on the running simulator: only when, right then, it lies inside
    /// `root` with no symbolic link on the way, so a link swapped in after
    /// the core's check cannot point it at another app of the computer.
    fn install<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
        app: &'a Path,
    ) -> BoxFuture<'a, Result<()>>;
    /// Starts the installed app with bundle id `bundle`, ending a running
    /// copy first.
    fn launch<'a>(&'a self, device: &'a DeviceId, bundle: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Taps `(x, y)` (ten-thousandths of the screen) and types `value`
    /// there, only while the element at that point is a password (secure
    /// text) field: anything else is refused and nothing is typed. `value`
    /// goes on no command line and into no error.
    fn type_password<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
        value: &'a SecretValue,
    ) -> BoxFuture<'a, Result<()>>;
    /// Log lines of the running simulator's apps, as `query` asks, oldest
    /// first, with how many earlier ones were left out. The core applies
    /// `grep` and its own limits again.
    fn logs<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimLogQuery,
    ) -> BoxFuture<'a, Result<SimLogs>>;
    /// Crash reports of apps on `device` (not of the system's processes)
    /// written in the last `seconds`, newest first.
    fn crashes<'a>(
        &'a self,
        device: &'a DeviceId,
        seconds: u32,
    ) -> BoxFuture<'a, Result<Vec<SimCrash>>>;
    /// The running simulator's accessibility tree.
    fn tree<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimTree>>;
    /// The label of the element at `at` (ten-thousandths of the screen) on
    /// the running simulator; empty where it has none.
    fn label_at<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
    ) -> BoxFuture<'a, Result<String>>;
    /// Copies the data container of the installed app `bundle` (a checked
    /// bundle id) on `device` into a new folder under `root`, a folder of
    /// Ovra's own: as clones where the disk can, so it costs little room.
    /// Keeps the newest few copies per app and device. Fails, copying
    /// nothing, when the app has no data container.
    fn save_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        root: &'a Path,
        before_restore: bool,
    ) -> BoxFuture<'a, Result<SavedAppData>>;
    /// The copies under `root` of `device`'s apps' data, newest first.
    fn saved_data<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SavedAppData>>>;
    /// Ends the app `bundle` and puts its copy `id` under `root` in place
    /// of its data container's contents.
    fn restore_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        root: &'a Path,
        id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;
    /// A checked [`SimSetting`] (`SimSetting::check`) on the running simulator.
    fn set<'a>(
        &'a self,
        device: &'a DeviceId,
        setting: &'a SimSetting,
    ) -> BoxFuture<'a, Result<()>>;
    /// Records the running app of a checked [`SimProfileQuery`] with
    /// Instruments and reads the recording back; the recording itself is
    /// not kept.
    fn profile<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimProfileQuery,
    ) -> BoxFuture<'a, Result<SimProfile>>;
    /// Log lines of the running simulator's installed apps as they are
    /// written, until the receiver is dropped or the simulator stops.
    fn follow<'a>(
        &'a self,
        device: &'a DeviceId,
    ) -> BoxFuture<'a, Result<tokio::sync::mpsc::Receiver<SimLogLine>>>;
}

/// A database found in a work dir, with how to reach it. The connection
/// string may hold a password: it stays in memory, goes to the client
/// program by environment only, and `Debug` leaves it out.
#[derive(Clone, PartialEq, Eq)]
pub struct FoundDb {
    pub info: crate::protocol::db::DbInfo,
    /// A `postgres://`, `mysql://` URL, or a SQLite file's absolute path.
    pub conn: String,
}

impl Debug for FoundDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FoundDb")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// The work dir's databases through the person's own `psql`, `mysql` and
/// `sqlite3` (implemented by `ovra-db`; `docs/specs/databases.md`). The
/// core checks every statement first; this runs it as given.
pub trait Databases: Send + Sync + Debug {
    /// The databases `.env` files, compose files and SQLite files of `dir`
    /// name. A folder with none answers an empty list.
    fn find<'a>(&'a self, dir: &'a Path) -> BoxFuture<'a, Result<Vec<FoundDb>>>;
    /// Its tables and columns; with `table`, that table's indexes and keys too.
    fn schema<'a>(
        &'a self,
        db: &'a FoundDb,
        table: Option<&'a str>,
    ) -> BoxFuture<'a, Result<DbSchema>>;
    /// Runs one statement, at most `limit` rows back. Without `write` the
    /// connection itself is read-only.
    fn run<'a>(
        &'a self,
        db: &'a FoundDb,
        sql: &'a str,
        limit: usize,
        write: bool,
    ) -> BoxFuture<'a, Result<DbRows>>;
    /// Saves the whole database to the file `to`; answers its size.
    fn snapshot<'a>(&'a self, db: &'a FoundDb, to: &'a Path) -> BoxFuture<'a, Result<u64>>;
    /// Puts the database back as the file `from` saved it.
    fn restore<'a>(&'a self, db: &'a FoundDb, from: &'a Path) -> BoxFuture<'a, Result<()>>;
    /// Deletes a snapshot file no longer kept.
    fn remove<'a>(&'a self, file: &'a Path) -> BoxFuture<'a, Result<()>>;
    /// Whether the connection's user may reach files or programs where the
    /// database runs: a Postgres superuser or member of the server-file
    /// roles, a MySQL user with FILE or SUPER. SQLite: never.
    fn privileged<'a>(&'a self, db: &'a FoundDb) -> BoxFuture<'a, Result<bool>>;
}

/// Public links to a port on this computer through the person's own
/// `cloudflared` or `ngrok` (implemented by `ovra-tunnel`;
/// `docs/specs/tunnels.md`). The core decides who may open one.
pub trait Tunnels: Send + Sync + Debug {
    /// Opens a link to `http://localhost:<port>` and answers its public
    /// `https://` URL. `ended` runs once if the link's program stops on its
    /// own later; not after [`Self::close`].
    fn open<'a>(
        &'a self,
        id: &'a TunnelId,
        port: u16,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<String>>;
    /// Closes the link; an unknown id does nothing.
    fn close(&self, id: &TunnelId);
}

/// What an agent does in a launched app. `target` is a ref of the app's
/// latest [`DesktopApps::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DesktopAction {
    Click {
        target: String,
    },
    /// Into `target`, or where the focus is.
    Type {
        target: Option<String>,
        text: String,
    },
    /// A key such as `Enter` or `Meta+S`.
    Key {
        key: String,
    },
}

/// Desktop apps an agent launched (implemented by `ovra-desktop`;
/// `docs/specs/desktop-apps.md`). It reaches only the processes it started.
/// The core decides who may launch one.
pub trait DesktopApps: Send + Sync + Debug {
    /// Whether apps can be launched on this computer at all; checked before
    /// the person is asked.
    fn ready(&self) -> Result<()>;
    /// Starts `command` (no shell) in `cwd` and answers how it is driven.
    /// `ended` runs once if it stops on its own later; not after
    /// [`Self::close`]. The core calls `close` for an app it did not keep,
    /// even one whose launch is still starting.
    fn launch<'a>(
        &'a self,
        id: &'a DesktopAppId,
        command: &'a [String],
        cwd: &'a Path,
        ended: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<DesktopKind>>;
    /// Its windows and their elements, each with a ref, as text.
    fn snapshot<'a>(&'a self, id: &'a DesktopAppId) -> BoxFuture<'a, Result<String>>;
    fn act<'a>(&'a self, id: &'a DesktopAppId, action: DesktopAction) -> BoxFuture<'a, Result<()>>;
    /// Its front window as a PNG, base64.
    fn screenshot<'a>(&'a self, id: &'a DesktopAppId) -> BoxFuture<'a, Result<String>>;
    /// Ends it; an unknown id does nothing.
    fn close(&self, id: &DesktopAppId);
}

/// Shells in pseudo-terminals (implemented by `ovra-pty`).
pub trait TerminalService: Send + Sync + Debug {
    /// Starts the user's shell in `cwd` and emits `terminals.output` and
    /// `terminals.exited` for it through `sink`.
    fn open(&self, cwd: PathBuf, size: TermSize, sink: EventSink) -> Result<TerminalId>;
    /// Like [`Self::open`], but runs `command` in its `cwd` instead of the
    /// shell; the terminal ends when it does. Services that cannot refuse.
    fn open_command(
        &self,
        command: CommandLine,
        size: TermSize,
        sink: EventSink,
    ) -> Result<TerminalId> {
        let _ = (command, size, sink);
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this computer's terminals run only shells",
        ))
    }
    /// Like [`Self::open_command`], for an agent's command (`line`, already
    /// in the sandbox when it must be): it gets only the environment a
    /// long run gets, never Ovra's own variables. Services that cannot
    /// refuse.
    fn open_agent(&self, line: CommandLine, size: TermSize, sink: EventSink) -> Result<TerminalId> {
        let _ = (line, size, sink);
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            "this computer has no terminals for agents",
        ))
    }
    /// What the terminal shows now, as text, with `history` lines that
    /// scrolled off above it. Answers for an ended terminal until it is
    /// closed. Services that cannot refuse.
    fn screen(&self, id: &TerminalId, history: usize) -> Result<TermScreen> {
        let _ = history;
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("terminal {} cannot show its screen here", id.0),
        ))
    }
    fn input(&self, id: &TerminalId, data: &str) -> Result<()>;
    fn resize(&self, id: &TerminalId, size: TermSize) -> Result<()>;
    /// Ends the shell if it still runs, and forgets the terminal;
    /// `terminals.exited` follows for a running shell.
    fn close(&self, id: &TerminalId) -> Result<()>;
    /// The kept tail of the output and the `seq` of the last output event
    /// it contains. Answers for an ended terminal until it is closed.
    fn scrollback(&self, id: &TerminalId) -> Result<(String, u64)>;
    /// How many shells still run; a remote core stays while any does
    /// (`docs/specs/ssh-remotes.md`, section 6).
    fn running(&self) -> usize {
        0
    }
    /// The commands the shells run in the foreground now; services that
    /// cannot tell answer none.
    fn commands(&self) -> Vec<TerminalCommand> {
        Vec::new()
    }
}

/// What a terminal shows ([`TerminalService::screen`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TermScreen {
    /// Its rows, trailing spaces and empty rows at the end cut, history
    /// first.
    pub text: String,
    /// The cursor's row and column on the screen, from 0.
    pub cursor: (u16, u16),
    /// The `seq` of the last output it shows, to tell when output stops.
    pub seq: u64,
    /// The program shows its own full screen (a TUI), with no history.
    pub alternate: bool,
    /// Its command still runs.
    pub running: bool,
}

/// What a long run calls once it ends, with its exit code.
pub type LongRunEnded = Box<dyn FnOnce(Option<i32>) + Send>;

/// A compose container of a project, as the person's docker lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContainerInfo {
    /// Docker's name for it, unique on the machine.
    pub name: String,
    /// Its compose service, such as `db`.
    pub service: String,
    pub running: bool,
}

/// How a project's containers report to the core.
pub trait ContainerSink: Send + Sync + Debug {
    /// The project's containers, whenever the list or a state changed.
    fn containers(&self, list: Vec<ContainerInfo>);
    /// A whole line a container wrote, on its output or its errors.
    fn output(&self, name: &str, line: String);
}

/// The person's own docker, read only (`docs/specs/logs.md`, containers):
/// the compose containers started from a project's folder, and what they
/// write. Ovra never starts, stops or runs anything in them.
pub trait Containers: Send + Sync + Debug {
    /// Watches the containers of `root` for as long as Ovra runs. A second
    /// call for the same root hands its reports to the new `sink` (a
    /// project added again), starting with the current list. Fails
    /// `unavailable` without docker.
    fn watch(&self, root: &Path, sink: Arc<dyn ContainerSink>) -> Result<()>;
}

/// What a debug adapter tells Ovra (`docs/specs/debugger.md`).
pub trait DebugSink: Send + Sync {
    /// An event, such as `stopped`, `output` or `terminated`, with its body.
    fn event(&self, event: &str, body: serde_json::Value);
    /// The adapter ended or closed its output; `stderr` is the end of what
    /// it wrote there. Called once, last.
    fn ended(&self, stderr: String);
}

/// Debug adapters Ovra runs for agents, spoken to over the Debug Adapter
/// Protocol on their stdio (`docs/specs/debugger.md`; implemented by
/// `ovra-debugger`). The core decides the line and sends each request; this
/// only runs the adapter and frames its messages. Requests the adapter
/// makes of Ovra (`runInTerminal`, `startDebugging`) are refused here.
pub trait Debuggers: Send + Sync + Debug {
    /// Starts the adapter `line` as it is (already in the sandbox when it
    /// must be) as debug session `id`; `sink` gets what it says.
    fn start(&self, id: &str, line: CommandLine, sink: Arc<dyn DebugSink>) -> Result<()>;
    /// Sends request `command` with `arguments` to session `id`: the
    /// response's body, or `bad_request` with the adapter's message when it
    /// refused, `not_found` when the session ended first.
    fn request(
        &self,
        id: &str,
        command: &str,
        arguments: serde_json::Value,
    ) -> BoxFuture<'static, Result<serde_json::Value>>;
    /// Ends the adapter and all it started; the sink's `ended` follows.
    fn stop(&self, id: &str);
}

/// Files the person pasted or dropped into a message box, kept in Ovra's
/// data folder, one folder per project (`docs/specs/attachments.md`;
/// implemented by `ovra-fs-index`). Paths are inside the project's folder.
pub trait Attachments: Send + Sync + Debug {
    /// The folder of `project`'s attachments, made or not; `None` where
    /// none are kept.
    fn folder(&self, project: &ProjectId) -> Option<PathBuf>;
    /// Makes the folder of `project`'s attachments when missing.
    fn make_folder(&self, project: &ProjectId) -> Result<()>;
    /// Writes `bytes` as the new file `path`; `Conflict` when it exists.
    /// Never follows a link.
    fn create(&self, project: &ProjectId, path: &RelPath, bytes: &[u8]) -> Result<()>;
    /// Whether `path` is a plain file or folder there, which no link
    /// leads to (the root is the folder itself).
    fn is_plain(&self, project: &ProjectId, path: &RelPath) -> bool;
    /// The bytes of the file `path`, never through a link.
    fn read(&self, project: &ProjectId, path: &RelPath) -> Result<Vec<u8>>;
    /// Marks `path` used now: what clean-up counts from.
    fn touch(&self, project: &ProjectId, path: &RelPath) -> Result<()>;
    /// Every attachment, of every project with a folder.
    fn list(&self) -> Result<Vec<AttachmentFile>>;
    /// Removes the files; a folder left empty goes too.
    fn remove(&self, project: &ProjectId, paths: &[RelPath]) -> Result<()>;
    /// Moves what the folder `from` (a project's old `.ovra-attachments`)
    /// holds into `project`'s folder, under the same names (a name taken
    /// already is numbered), and removes `from` with its `.gitignore`.
    /// Links and special files are left out. How many files moved.
    fn adopt(&self, project: &ProjectId, from: &Path) -> Result<usize>;
}

/// One file of [`Attachments::list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttachmentFile {
    pub project: ProjectId,
    pub path: RelPath,
    pub bytes: u64,
    /// When it was made or last used, in Unix milliseconds.
    pub used_ms: u64,
}

/// Commands Ovra runs for agents outside their process, each with its
/// output in a log file (`docs/specs/long-runs.md`; implemented by
/// `ovra-pty`). The core decides and wraps the command; this only runs it.
pub trait LongRuns: Send + Sync + Debug {
    /// Starts `line` as it is (already in the sandbox when it must be),
    /// its output to the file `log`, made anew with its folder. `ended`
    /// gets the exit code once it ends (`None`: killed, or not known).
    fn start(&self, id: &str, line: CommandLine, log: PathBuf, ended: LongRunEnded) -> Result<()>;
    /// The last `max` bytes of `log` as text, and whether there was more.
    fn tail(&self, log: &Path, max: usize) -> Result<(String, bool)>;
    /// Up to `max` bytes of `log` from byte `from` on: what the task's log
    /// reads as the run writes (`docs/specs/logs.md`).
    fn read_at(&self, log: &Path, from: u64, max: usize) -> Result<Vec<u8>>;
    /// Stops the run `id` with what it started; its `ended` follows.
    fn stop(&self, id: &str);
}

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
/// reports what it did through [`AgentHost::sandboxed`].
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

/// What the core asks a [`LanguageServers`] service to start.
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
    pub server: crate::ext::Server,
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

/// Language servers found on the machine and run through the sandbox
/// (ADR 0007; implemented by `ovra-lsp`). Trust, URIs and the requests a
/// server makes are the core's job; this is the process.
pub trait LanguageServers: Send + Sync + Debug {
    /// The servers Ovra knows and then those of `extra`, one per
    /// language, and where each was found.
    fn known(&self, extra: Vec<ExtServer>) -> BoxFuture<'_, Vec<KnownServer>>;
    /// The sandbox servers run in; `None` when they run unsandboxed.
    fn sandbox(&self) -> Option<String>;
    /// Starts the server for `spec.language` in the project root, through
    /// the sandbox. Without one, Ovra's own run unsandboxed (ADR 0007),
    /// an extension's only when [`ExtServer::unsandboxed`]. `not_found`
    /// when no server is known or installed for the language; an error
    /// when the sandbox is available but cannot wrap the server. Each message the server writes goes to
    /// [`ServerHost::message`] in order, held back while
    /// [`ServerHost::busy`]; [`ServerHost::exited`] comes once, last.
    fn start(&self, spec: ServerSpec, host: ServerHost) -> BoxFuture<'_, Result<StartedServer>>;
    /// Runs a formatter or linter once through the sandbox, with the
    /// project readable, its own cache folder writable and no network.
    /// Without a sandbox it runs unsandboxed only when `run.unsandboxed`
    /// (`unavailable` otherwise), with the environment of an unsandboxed
    /// server. `not_found` when the program
    /// is not installed; `unavailable` when it was cut off at
    /// `run.timeout`.
    fn run_tool(&self, run: ToolRun) -> BoxFuture<'_, Result<ToolOutput>>;
    /// The sandbox background runs go in; `None` when none can hold them
    /// here, and they run only unsandboxed by the person's choice.
    fn background_sandbox(&self) -> Option<String> {
        None
    }
    /// Runs an extension's background command once: through the sandbox
    /// when [`LanguageServers::background_sandbox`] names one, else only
    /// with `job.unsandboxed` (`unavailable` otherwise). The environment
    /// is cleared to `PATH`, `HOME` (its data folder), its temporary
    /// folder, `LANG` and the proxy variables. Cut off at
    /// [`BACKGROUND_TIMEOUT`]; an error says why it failed.
    fn run_background(&self, job: BackgroundJob) -> BoxFuture<'_, Result<()>> {
        let _ = job;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "background commands cannot run here",
            ))
        })
    }
    /// Deletes what the service keeps for `project` (its servers' cache
    /// folders), after the core stopped its servers because its trust was
    /// taken back or it was removed. Never touches the project's files.
    fn forget(&self, project: &ProjectId) {
        let _ = project;
    }
    /// Deletes the cache folders of extension `ext`'s servers, formatters
    /// and linters in every project, after it was removed.
    fn forget_ext(&self, ext: &str) {
        let _ = ext;
    }
}

/// One running language server.
pub trait RunningServer: Send + Sync + Debug {
    /// Writes one message to the server.
    fn send(&self, message: serde_json::Value) -> Result<()>;
    /// Kills the server if it still runs; [`ServerHost::exited`] follows.
    /// The core asks it to shut down politely first.
    fn stop(&self);
}

/// Per-session HTTP proxies that are a sandbox's only way out
/// (`docs/specs/security.md`; implemented by `ovra-netproxy`). Each allows
/// [`NetProxy::base`] plus the project's allowlist and refuses everything
/// else, loopback and private addresses whatever the name.
pub trait NetProxy: Send + Sync + Debug {
    /// What sessions may reach whatever their project: the hosts each
    /// provider's agent itself needs, every provider's together.
    fn base(&self) -> Allowlist;
    /// Starts the proxy of `session`, which allows `allow` and the hosts
    /// `agent`'s provider itself needs (ADR 0011) until
    /// [`NetProxy::stop`]; a server pod's (`agent` is `None`) allows
    /// `base()`. It adds each of `secrets` (the project's, fixed for this
    /// run) to requests for its host (`docs/specs/secrets.md`). Returns
    /// what [`ProfileNetwork::Proxy`] needs.
    fn start(
        &self,
        session: SessionId,
        agent: Option<AgentKind>,
        allow: Allowlist,
        refusals: NetReporter,
        secrets: Vec<SecretInfo>,
    ) -> BoxFuture<'_, Result<NetStarted>>;
    /// Starts the proxy of an extension's background run (`session` names
    /// it): CONNECT only, port 443 only, exactly `hosts` (DNS names) and
    /// nothing of any base list, each checked against the addresses it
    /// resolves to as every proxy's are. It adds no secrets. A proxy that
    /// cannot answers `unavailable`.
    fn start_hosts(
        &self,
        session: SessionId,
        hosts: Vec<String>,
        refusals: NetReporter,
    ) -> BoxFuture<'_, Result<NetStarted>> {
        let _ = (session, hosts, refusals);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this netproxy cannot limit an extension",
            ))
        })
    }
    /// One GET for an extension's Python tool
    /// (`docs/specs/ext-python-tools.md`): `url` must be `https://` on
    /// port 443 to exactly one of `hosts`, checked against the addresses
    /// it resolves to as every proxy's are, through the person's own
    /// proxy where they set one. No cookies, credentials or secrets of
    /// the person's; a redirect is answered, not followed; the body is
    /// cut to `max` bytes. A netproxy that cannot
    /// answers `unavailable`.
    fn fetch(&self, hosts: Vec<String>, url: String, max: usize) -> BoxFuture<'_, Result<Fetched>> {
        let _ = (hosts, url, max);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this netproxy cannot fetch for an extension",
            ))
        })
    }
    /// The door of `session`'s running proxy for its agent browser
    /// (`docs/specs/browser-in-sandbox.md`), opened on the first call: the
    /// same base, project list and loopback grants as the session's, kept
    /// in step, no secrets, and the sites the person allowed that browser
    /// alone ([`NetProxy::allow_browser`]). `not_found` for a session without
    /// a proxy; `unavailable` where a proxy cannot keep a browser apart.
    fn browser(&self, session: &SessionId) -> BoxFuture<'_, Result<NetStarted>> {
        let _ = session;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this netproxy cannot keep a browser apart",
            ))
        })
    }
    /// Lets `session`'s browser door reach `site` too, and nothing else of
    /// the session's: the person allowed that site for this browser. Does
    /// nothing for a session without a proxy.
    fn allow_browser(&self, session: &SessionId, site: AllowedHost) {
        let _ = (session, site);
    }
    /// Replaces a running proxy's project allowlist; new connections follow
    /// it. Does nothing for a session without a proxy.
    fn update(&self, session: &SessionId, allow: Allowlist);
    /// Replaces the loopback grants of a running proxy: the managed
    /// servers it may reach as `localhost:<port>` (ADR 0008). An empty list
    /// revokes all. Does nothing for a session without a proxy.
    fn grant(&self, session: &SessionId, grants: Vec<LoopbackGrant>);
    /// Stops the proxy and its connections. Does nothing without one.
    fn stop(&self, session: &SessionId);
}

/// What [`NetProxy::fetch`] got back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub status: u16,
    pub body: Vec<u8>,
    /// The body was longer than asked for.
    pub cut: bool,
}

/// Opens a connection to one port in a server pod, never a host port.
pub type PodDial = Arc<dyn Fn() -> BoxFuture<'static, Result<PodConn>> + Send + Sync>;

/// One managed server a session's netproxy may reach (ADR 0008).
#[derive(Clone)]
pub struct LoopbackGrant {
    pub server: ServerId,
    pub port: u16,
    pub generation: u64,
    pub dial: PodDial,
}

impl Debug for LoopbackGrant {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoopbackGrant")
            .field("server", &self.server)
            .field("port", &self.port)
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// A started netproxy: its address and, if it adds secrets, the CA
/// bundle for the sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetStarted {
    pub address: String,
    pub ca_bundle: Option<PathBuf>,
}

/// A request a netproxy saw end (`docs/specs/network-tab.md`). A tunnel
/// it does not look into has no method, path or status.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetRecord {
    pub method: Option<String>,
    pub host: String,
    pub port: u16,
    pub path: Option<String>,
    pub status: Option<u16>,
    pub sent: Option<u64>,
    pub received: Option<u64>,
    pub ms: Option<u64>,
    pub error: Option<String>,
}

/// How a netproxy reports one session's refusals to the core. Cheap to clone.
#[derive(Debug, Clone)]
pub struct NetReporter {
    project: ProjectId,
    session: SessionId,
    sink: EventSink,
    /// Where refusals are written to the audit log; `None` in tests of
    /// other crates.
    core: Option<crate::core::WeakCore>,
    /// Shared by the clones of one session's reporter.
    limit: Arc<std::sync::Mutex<RefusalWindow>>,
    /// Whether the person lets the session use a key; `None` refuses.
    consent: Option<KeyConsent>,
    /// Where passed requests go besides the core: tests of netproxies.
    #[cfg(feature = "fakes")]
    watch: Option<PassedWatch>,
}

#[cfg(feature = "fakes")]
#[derive(Clone)]
struct PassedWatch(Arc<dyn Fn(&NetRecord) + Send + Sync>);

#[cfg(feature = "fakes")]
impl Debug for PassedWatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PassedWatch")
    }
}

/// Asks whether a session may use a key, by the project's `UseKey` rules
/// or the person (`docs/specs/secrets-consent.md`). `true`: add it.
#[derive(Clone)]
pub struct KeyConsent(Arc<AskKey>);

type AskKey = dyn Fn(&SecretInfo) -> BoxFuture<'static, bool> + Send + Sync;

impl KeyConsent {
    pub fn new(
        ask: impl Fn(&SecretInfo) -> BoxFuture<'static, bool> + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(ask))
    }
}

impl Debug for KeyConsent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("KeyConsent")
    }
}

/// Refusals recorded in the current minute, and those left out.
#[derive(Debug)]
struct RefusalWindow {
    started: std::time::Instant,
    recorded: u32,
    left_out: u32,
}

/// Refusals one session records per minute; an agent in a loop must not
/// fill the audit log or flood the UI.
const MAX_REFUSALS_PER_MINUTE: u32 = 30;
/// Hosts and reasons are cut to this many characters.
const MAX_REFUSAL_TEXT: usize = 255;

impl NetReporter {
    pub fn new(project: ProjectId, session: SessionId, sink: EventSink) -> Self {
        Self {
            project,
            session,
            sink,
            core: None,
            limit: Arc::new(std::sync::Mutex::new(RefusalWindow {
                started: std::time::Instant::now(),
                recorded: 0,
                left_out: 0,
            })),
            consent: None,
            #[cfg(feature = "fakes")]
            watch: None,
        }
    }

    /// Also hands each passed request to `watch`, for tests of netproxies
    /// that have no core behind the reporter.
    #[cfg(feature = "fakes")]
    pub fn watch_passed(mut self, watch: impl Fn(&NetRecord) + Send + Sync + 'static) -> Self {
        self.watch = Some(PassedWatch(Arc::new(watch)));
        self
    }

    /// Who decides whether the session may use a key.
    pub fn with_key_consent(mut self, consent: KeyConsent) -> Self {
        self.consent = Some(consent);
        self
    }

    /// Whether the proxy may add `secret` to a request now. Waits while
    /// the person is asked; without a [`KeyConsent`] it refuses.
    pub fn key_consent(&self, secret: &SecretInfo) -> BoxFuture<'static, bool> {
        match &self.consent {
            Some(consent) => (consent.0)(secret),
            None => Box::pin(std::future::ready(false)),
        }
    }

    /// The session's project, whose secrets the proxy adds.
    pub fn project(&self) -> &ProjectId {
        &self.project
    }

    /// The proxy added secret `name` to a request for `host`: written to
    /// the audit log as `SecretUsed`, never with the value.
    pub fn secret_used(&self, name: &str, host: &str) {
        if let Some(core) = self.core.as_ref().and_then(|c| c.upgrade()) {
            crate::audit::record(
                &core,
                &self.project,
                Some(&self.session),
                AuditEvent::SecretUsed {
                    name: name.to_owned(),
                    host: host.to_owned(),
                },
            );
        }
    }

    pub(crate) fn with_core(mut self, core: Option<crate::core::WeakCore>) -> Self {
        self.core = core;
        self
    }

    /// The proxy let a request through and it ended: kept for the task's
    /// Network tab, in memory only.
    pub fn passed(&self, record: NetRecord) {
        #[cfg(feature = "fakes")]
        if let Some(watch) = &self.watch {
            (watch.0)(&record);
        }
        if let Some(core) = self.core.as_ref().and_then(|c| c.upgrade()) {
            core.net().record(&self.project, &self.session, record);
        }
    }

    /// The proxy refused a connection to `host` (`host:port`): written to
    /// the audit log as `NetworkRefused` and shown to every front end, at
    /// most 30 a minute for one session. The first refusal after a full
    /// minute says how many were left out.
    pub fn refused(&self, host: &str, reason: &str) {
        // Every refusal is a row of the Network tab, whose ring bounds
        // them; only the audit log and the events are limited.
        if let Some(core) = self.core.as_ref().and_then(|c| c.upgrade()) {
            let (name, port) = match host.rsplit_once(':') {
                Some((name, port)) => (name, port.parse().unwrap_or(0)),
                None => (host, 0),
            };
            let row = NetRecord {
                host: name.to_owned(),
                port,
                error: Some(reason.chars().take(MAX_REFUSAL_TEXT).collect()),
                ..NetRecord::default()
            };
            core.net().record(&self.project, &self.session, row);
        }
        let left_out = {
            let mut window = self
                .limit
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut left_out = None;
            if window.started.elapsed() >= std::time::Duration::from_secs(60) {
                left_out = Some(window.left_out).filter(|n| *n > 0);
                *window = RefusalWindow {
                    started: std::time::Instant::now(),
                    recorded: 0,
                    left_out: 0,
                };
            }
            if window.recorded >= MAX_REFUSALS_PER_MINUTE {
                window.left_out += 1;
                return;
            }
            window.recorded += 1;
            left_out
        };
        if let Some(n) = left_out {
            self.record(
                "(more)",
                &format!("{n} more refusals in the last minute were left out"),
            );
        }
        self.record(host, reason);
    }

    fn record(&self, host: &str, reason: &str) {
        let cut = |text: &str| text.chars().take(MAX_REFUSAL_TEXT).collect::<String>();
        let (host, reason) = (cut(host), cut(reason));
        let (host, reason) = (host.as_str(), reason.as_str());
        if let Some(core) = self.core.as_ref().and_then(|c| c.upgrade()) {
            crate::browser::refused(&core, &self.session, host, reason);
            crate::audit::record(
                &core,
                &self.project,
                Some(&self.session),
                AuditEvent::NetworkRefused {
                    host: host.to_owned(),
                    reason: reason.to_owned(),
                },
            );
        }
        self.sink.emit(NetproxyEvent::Refused {
            project: self.project.clone(),
            session: self.session.clone(),
            host: host.to_owned(),
            reason: reason.to_owned(),
        });
    }
}

/// The sandbox one work dir's servers share (ADR 0008).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PodSpec {
    pub project: ProjectId,
    /// The main checkout or a worker's worktree: one pod each.
    pub work_dir: PathBuf,
    /// The agent's profile for `work_dir`, with the pod's own netproxy and
    /// every defined port in `expose`.
    pub profile: SandboxProfile,
    /// Run without the sandbox, on a system that has none, where
    /// [`DevServers::runs_unsandboxed`]: its servers listen on the host's
    /// loopback as the person's own would. The core sets it only for the
    /// person's starts and agents at Full access.
    pub unsandboxed: bool,
}

/// One start of a defined server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DevServerSpec {
    pub id: ServerId,
    pub generation: u64,
    /// Built by the core from the definition, with `PORT` and `HOST` set.
    pub line: CommandLine,
    pub port: u16,
    /// `None`: ready when `port` accepts a connection.
    pub ready: Option<ServerReady>,
}

/// How running servers report to the core. Every report names the start
/// it is about, so a late one from an old generation can be dropped.
pub trait ServerSink: Send + Sync + Debug {
    /// New lines of output: stdout and stderr merged, ANSI kept, without
    /// line endings.
    fn output(&self, id: &ServerId, generation: u64, lines: Vec<String>);
    /// `Ready` once its check passes, then `Exited` or `Failed`.
    fn status(&self, id: &ServerId, generation: u64, status: ServerStatus);
}

/// One step of a work dir's setup (`.ovra/worktree.json`,
/// `docs/specs/worktree-setup.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetupStep {
    /// Built by the core: the program and its arguments without a shell,
    /// in the work dir, with `OVRA_WORKTREE_ROOT`, `OVRA_MAIN_ROOT` and
    /// `OVRA_PORT` set.
    pub line: CommandLine,
    pub timeout: Duration,
}

/// How [`DevServers::setup`] reports while its steps run.
pub trait SetupSink: Send + Sync + Debug {
    /// Step `index` (from 0) starts.
    fn step(&self, index: usize);
    /// New lines of that step's output: stdout and stderr merged, without
    /// line endings.
    fn output(&self, index: usize, lines: Vec<String>);
}

/// How [`DevServers::setup`] ended. After a failed step the rest do not run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SetupEnd {
    Done,
    /// Step `step` exited with `code` (`None`: ended by a signal), or could
    /// not start (`reason`).
    Failed {
        step: usize,
        code: Option<i32>,
        reason: Option<String>,
    },
    /// Step `step` ran longer than its timeout and was killed.
    TimedOut {
        step: usize,
    },
}

/// A connection to a port in a pod, both ways.
pub trait PodStream: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> PodStream for T {}

pub type PodConn = Box<dyn PodStream>;

/// Dev servers in sandbox pods (`docs/specs/servers-and-browser.md`;
/// implemented by `ovra-servers`). The core keeps definitions, states,
/// logs and grants; the service keeps processes and pods.
pub trait DevServers: Send + Sync + Debug {
    fn status(&self) -> SandboxStatus;
    /// Starts `server` in the pod of `pod.work_dir`, making the pod if
    /// needed, and returns at once; it reports through `sink`.
    fn start(&self, pod: &PodSpec, server: DevServerSpec, sink: Arc<dyn ServerSink>) -> Result<()>;
    /// SIGTERM to its process group, SIGKILL after `grace`; the end is
    /// reported through its sink. The pod ends with its last server.
    /// Does nothing for a server that is not running.
    fn stop(&self, id: &ServerId, grace: Duration);
    /// A connection to `port` in the pod of `work_dir`, for the netproxy
    /// and the person's forward. Never to a host port.
    fn connect(&self, work_dir: PathBuf, port: u16) -> BoxFuture<'_, Result<PodConn>>;
    /// Runs `steps` once, in order, in the pod of `pod.work_dir` (making it
    /// if needed), each killed with its process group after its timeout. Reports through `sink`; dropping
    /// the future kills the running step.
    fn setup(
        &self,
        pod: &PodSpec,
        steps: Vec<SetupStep>,
        sink: Arc<dyn SetupSink>,
    ) -> BoxFuture<'_, Result<SetupEnd>>;
    /// Resolves once no pod of `work_dir` runs: its last server ended and
    /// its process exited. At once when none runs.
    fn pod_ended(&self, work_dir: PathBuf) -> BoxFuture<'_, ()>;
    /// The pid of the process at the root of `work_dir`'s pod while one
    /// runs, so its servers' memory and CPU can be counted. Services that
    /// cannot tell say `None`.
    fn pod_pid(&self, work_dir: &Path) -> Option<u32> {
        let _ = work_dir;
        None
    }
    /// Whether, while [`DevServers::status`] says no sandbox is there, it
    /// runs pods with [`PodSpec::unsandboxed`] (macOS until its sandbox is
    /// verified).
    fn runs_unsandboxed(&self) -> bool {
        false
    }
    /// Where the files of `root` are served read only for Preview, without
    /// a dev server: `http://localhost:<port>/<token>/`, the same address
    /// for the same folder. Pages may reach the web (`https:`) only when
    /// `open_web`; otherwise only that server.
    fn pages(&self, root: PathBuf, open_web: bool) -> BoxFuture<'_, Result<String>> {
        let _ = (root, open_web);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "pages cannot be shown here",
            ))
        })
    }
}

/// How a session's browser reports to the core.
pub trait BrowserSink: Send + Sync + Debug {
    /// A screencast frame (JPEG, base64), while the page's screencast is on.
    fn frame(&self, page: &PageId, jpeg: String, metadata: FrameMetadata);
    /// A page opened, navigated or changed its title.
    fn page(&self, info: PageInfo);
    /// A page closed, by itself, by `close` or with its browser.
    fn closed(&self, page: &PageId);
    /// Whether the page may load `origin` (`scheme://host[:port]`), asked
    /// before a navigation to an origin that is not a granted server.
    fn navigation(&self, page: &PageId, origin: String) -> BoxFuture<'_, bool>;
}

/// Where an element of a page is and what it is called, for the person
/// watching the agent (`browser.acting`): its middle in CSS pixels of the
/// viewport, and its accessible name, or its role without one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Located {
    pub x: i32,
    pub y: i32,
    pub name: String,
}

/// What an agent does on a page. `target` is a ref of the page's latest
/// [`Browser::snapshot`] (`e12`, `f2e7`); an older ref fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageAction {
    Navigate {
        url: String,
    },
    Back,
    Forward,
    Reload,
    Click {
        target: String,
        button: MouseButton,
        double: bool,
        /// Alt 1, Ctrl 2, Meta 4, Shift 8.
        modifiers: u8,
    },
    Type {
        target: String,
        text: String,
        submit: bool,
    },
    Press {
        key: String,
    },
    /// Until `text` shows and `text_gone` is gone, or `timeout`.
    WaitFor {
        text: Option<String>,
        text_gone: Option<String>,
        timeout: Duration,
    },
    /// The pointer over the element, without a press.
    Hover {
        target: String,
    },
    /// A finger's tap, as a phone sends it: touchstart, then touchend.
    Tap {
        target: String,
    },
    /// The wheel over the element, or over the middle of the page.
    Scroll {
        target: Option<String>,
        dx: i32,
        dy: i32,
    },
    /// Press on `from`, move to `to`, release.
    Drag {
        from: String,
        to: String,
    },
    /// The options of a `<select>` whose value or text is one of `values`.
    Select {
        target: String,
        values: Vec<String>,
    },
    /// Outlines the element with `note` beside it, for the person watching
    /// the page, until the page is touched; `None` takes it away.
    Point {
        target: Option<String>,
        note: String,
    },
    /// Sizes the viewport as a device does.
    Emulate(Viewport),
}

/// A viewport: its size in CSS pixels, its pixel ratio, and whether it is
/// a phone's or a tablet's (mobile layout and touch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Viewport {
    pub width: u32,
    pub height: u32,
    pub scale: u8,
    pub mobile: bool,
}

impl Viewport {
    /// The named preset: `phone`, `tablet` or `desktop`.
    pub fn named(name: &str) -> Option<Self> {
        let (width, height, scale, mobile) = match name {
            "phone" => (390, 844, 2, true),
            "tablet" => (820, 1180, 2, true),
            "desktop" => (1280, 800, 1, false),
            _ => return None,
        };
        Some(Self {
            width,
            height,
            scale,
            mobile,
        })
    }
}

/// An element: a snapshot ref or a pick.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ElementRef {
    Ref(String),
    Pick(String),
}

/// An accessibility problem `audit` found: the rule it breaks, where
/// (a short CSS path) and the element's text, both from the page.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AuditFinding {
    pub rule: String,
    pub element: String,
    #[serde(default)]
    pub text: String,
}

/// One console message, numbered from 1 per page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleEntry {
    pub n: u64,
    /// `log`, `info`, `warning`, `error` or `debug`.
    pub level: String,
    pub text: String,
    /// Where it was logged or thrown, innermost first; for errors and
    /// warnings only.
    pub stack: Vec<crate::protocol::browser::StackFrame>,
}

/// One request the page made, numbered from 1 per page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NetworkEntry {
    pub n: u64,
    pub method: String,
    pub url: String,
    /// `None` while it runs or when it failed.
    pub status: Option<u16>,
    /// Why it failed (refused by the netproxy, for example).
    pub error: Option<String>,
}

/// What `inspect` finds: the element as a pick (without a note) and a
/// cropped PNG of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inspected {
    pub element: Pick,
    pub png: Vec<u8>,
}

/// A made-up answer for the page's `fetch` and XHR requests whose URL
/// matches `url` (`*` matches anything): the page sees `status` and `body`
/// without the request leaving the browser.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub url: String,
    pub status: u16,
    pub content_type: String,
    pub body: String,
}

/// How fast a page loaded and how heavy it is, as the browser measured it:
/// numbers only, read in Ovra's isolated world. Times are milliseconds
/// from the navigation's start; `None` where the page has none yet.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PageMetrics {
    /// Time to first byte.
    pub ttfb_ms: Option<u64>,
    /// First contentful paint.
    pub fcp_ms: Option<u64>,
    /// Largest contentful paint.
    pub lcp_ms: Option<u64>,
    pub dom_content_loaded_ms: Option<u64>,
    pub load_ms: Option<u64>,
    /// Cumulative layout shift, without shifts right after input.
    pub cls: Option<f64>,
    /// Animation frames longer than 50 ms, and the time they blocked input.
    pub long_frames: u64,
    pub blocking_ms: u64,
    /// Requests the page made, and the bytes they and the page took.
    pub requests: u64,
    pub transfer_bytes: u64,
    pub dom_nodes: u64,
    pub js_heap_bytes: Option<u64>,
}

/// A request body or an answer's body, as `browser_request` gets it:
/// text up to the service's cap, and the whole size in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Body {
    /// Empty for a binary body.
    pub text: String,
    pub bytes: u64,
    pub binary: bool,
    /// Whether `text` stops short of the whole body.
    pub cut: bool,
}

/// One request in full (`browser_request`, `browser_har`): what `network`
/// lists, with its headers and, when asked for, its bodies. Headers come
/// as the browser saw them; the core hides credentials before an agent
/// sees them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestDetail {
    pub entry: NetworkEntry,
    /// CDP's resource type: `Document`, `XHR`, `Fetch`, `Script`, ...
    pub resource: String,
    /// The URL of the document that sent it, which may be another origin
    /// than the page's now.
    pub sender: String,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
    pub mime_type: String,
    /// When it started, in milliseconds since the Unix epoch, and how long
    /// it took until its answer finished.
    pub started_ms: Option<u64>,
    pub took_ms: Option<u64>,
    pub request_body: Option<Body>,
    /// `None` when not asked for, still loading, or no longer kept.
    pub response_body: Option<Body>,
}

/// A network the page seems to be on (`browser_conditions`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Throttle {
    Offline,
    #[serde(rename = "slow_3g")]
    Slow3g,
    #[serde(rename = "fast_3g")]
    Fast3g,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorScheme {
    Light,
    Dark,
}

/// What a page is made to believe about its world: each `None` or `false`
/// is the browser's own. Setting conditions replaces all earlier ones.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Conditions {
    pub network: Option<Throttle>,
    /// How many times slower the CPU runs, 2 to 20.
    pub cpu: Option<u8>,
    pub color_scheme: Option<ColorScheme>,
    pub reduced_motion: bool,
    /// A BCP 47 tag such as `de-DE`.
    pub locale: Option<String>,
    /// An IANA name such as `Asia/Tokyo`.
    pub timezone: Option<String>,
    /// Latitude and longitude.
    pub geolocation: Option<(f64, f64)>,
}

impl Conditions {
    /// The short marks the person sees on Preview while they hold, in a
    /// fixed order; none for the browser's own world.
    pub fn labels(&self) -> Vec<String> {
        let mut labels = Vec::new();
        if let Some(network) = self.network {
            labels.push(
                match network {
                    Throttle::Offline => "Offline",
                    Throttle::Slow3g => "Slow 3G",
                    Throttle::Fast3g => "Fast 3G",
                }
                .to_owned(),
            );
        }
        if let Some(cpu) = self.cpu {
            labels.push(format!("CPU {cpu}x slower"));
        }
        match self.color_scheme {
            Some(ColorScheme::Dark) => labels.push("Dark".to_owned()),
            Some(ColorScheme::Light) => labels.push("Light".to_owned()),
            None => {}
        }
        if self.reduced_motion {
            labels.push("Reduced motion".to_owned());
        }
        labels.extend(self.locale.clone());
        labels.extend(self.timezone.clone());
        if self.geolocation.is_some() {
            labels.push("Location".to_owned());
        }
        labels
    }
}

/// Where a page keeps data (`browser_storage`), for its own origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StorageKind {
    Cookies,
    LocalStorage,
    SessionStorage,
    Indexeddb,
    ServiceWorkers,
}

/// What `browser_storage` does. `key` names a cookie or a storage item;
/// for IndexedDB, `database/store` lists that store's first records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StorageOp {
    Get {
        kind: StorageKind,
        key: Option<String>,
    },
    Set {
        kind: StorageKind,
        key: String,
        value: String,
    },
    Clear {
        kind: StorageKind,
    },
}

/// What `browser_profile` measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Profiling {
    /// Where the page's time went: values are milliseconds.
    Cpu,
    /// Where the page allocated what is still alive: values are bytes.
    Heap,
}

/// One function of a profile, with its own share and its share with
/// what it called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileLine {
    pub function: String,
    pub url: String,
    /// Line and column in `url`, from 1.
    pub line: u32,
    pub column: u32,
    /// Where that is in the original source, if the page has a map.
    pub source: Option<crate::protocol::browser::SourcePlace>,
    pub own: u64,
    pub total: u64,
}

/// A summary of a CPU or heap profile: the functions with the largest
/// own share first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub kind: Profiling,
    pub took_ms: u64,
    /// For a heap profile: the page's JavaScript heap, used and all.
    pub heap: Option<(u64, u64)>,
    pub top: Vec<ProfileLine>,
}

/// A Chromium per agent session, in the session's sandbox and driven over
/// a CDP pipe (ADR 0009; implemented by `ovra-browser`). Page content it
/// returns is untrusted; the core wraps it before an agent sees it.
pub trait Browser: Send + Sync + Debug {
    fn status(&self) -> SandboxStatus;
    /// Why `status` is unavailable, as a code the UI can act on; `None`
    /// while it is available.
    fn refusal(&self) -> Option<BrowserRefusal>;
    /// Opens a page at `url`, first starting the session's browser in
    /// `profile` with `sink` if it does not run. `size` is the viewport
    /// in CSS pixels. The core's `profile` holds only the session's
    /// netproxy: its `work_dir` is an empty placeholder that the service
    /// replaces with the browser's own fresh profile folder, and it lets
    /// the browser read and write nothing else.
    fn open(
        &self,
        session: SessionId,
        profile: SandboxProfile,
        url: String,
        size: Option<(u32, u32)>,
        sink: Arc<dyn BrowserSink>,
    ) -> BoxFuture<'_, Result<PageInfo>>;
    fn close(&self, page: &PageId) -> BoxFuture<'_, Result<()>>;
    /// Ends the session's browser and its pages. Does nothing without one.
    fn end(&self, session: &SessionId);
    /// The pid of the session's browser process while it runs, so its
    /// memory and CPU can be counted. Services that cannot tell say `None`.
    fn pid(&self, session: &SessionId) -> Option<u32> {
        let _ = session;
        None
    }
    /// Turns the page's screencast on or off.
    fn screencast(&self, page: &PageId, on: bool) -> Result<()>;
    /// The person's input, for a page they took over.
    fn input(&self, page: &PageId, event: InputEvent) -> BoxFuture<'_, Result<()>>;
    /// The accessibility tree as text, one line per element with its ref,
    /// below `target` if given and `depth` levels deep at most.
    fn snapshot(
        &self,
        page: &PageId,
        target: Option<String>,
        depth: Option<u32>,
    ) -> BoxFuture<'_, Result<String>>;
    fn act(&self, page: &PageId, action: PageAction) -> BoxFuture<'_, Result<()>>;
    /// Where `target` (a ref of the latest snapshot) is now, and its name;
    /// scrolled into view first only when `scroll`, for a step that scrolls
    /// it anyway, so watching never changes what the page sees. Services
    /// that cannot tell refuse.
    fn locate(&self, page: &PageId, target: &str, scroll: bool) -> BoxFuture<'_, Result<Located>> {
        let _ = (page, target, scroll);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "cannot locate elements",
            ))
        })
    }
    /// Up to `limit` console messages numbered above `since`.
    fn console(&self, page: &PageId, since: u64, limit: usize) -> Result<Vec<ConsoleEntry>>;
    /// Up to `limit` requests numbered above `since`.
    fn network(&self, page: &PageId, since: u64, limit: usize) -> Result<Vec<NetworkEntry>>;
    /// A PNG of the viewport, the whole page, or one element.
    fn screenshot(
        &self,
        page: &PageId,
        target: Option<String>,
        full_page: bool,
    ) -> BoxFuture<'_, Result<Vec<u8>>>;
    /// The element at `x`, `y` (CSS pixels of the viewport), or its
    /// ancestor `up` levels above, with a new `pick_id`.
    fn pick_at(&self, page: &PageId, x: i32, y: i32, up: u32) -> BoxFuture<'_, Result<Pick>>;
    fn inspect(&self, page: &PageId, element: ElementRef) -> BoxFuture<'_, Result<Inspected>>;
    /// Answers the page's matching `fetch` and XHR requests from
    /// `routes`, the first that matches; an empty list ends it.
    fn route(&self, page: &PageId, routes: Vec<Route>) -> BoxFuture<'_, Result<()>> {
        let _ = (page, routes);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser answers no requests itself",
            ))
        })
    }
    /// The page's accessibility problems: missing names, labels and
    /// alt text, low contrast, skipped headings, no language or title.
    fn audit(&self, page: &PageId) -> BoxFuture<'_, Result<Vec<AuditFinding>>> {
        let _ = page;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser audits no pages",
            ))
        })
    }
    /// How fast the page loaded and how heavy it is.
    fn metrics(&self, page: &PageId) -> BoxFuture<'_, Result<PageMetrics>> {
        let _ = page;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser measures no pages",
            ))
        })
    }
    /// Request `n` of `page` (as `network` numbers it) with its headers,
    /// and its bodies when `bodies`.
    fn request(&self, page: &PageId, n: u64, bodies: bool) -> BoxFuture<'_, Result<RequestDetail>> {
        let _ = (page, n, bodies);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser keeps no requests",
            ))
        })
    }
    /// Makes `page` believe `conditions`, replacing earlier ones; its
    /// `PageInfo::conditions` says them from then on.
    fn conditions(&self, page: &PageId, conditions: Conditions) -> BoxFuture<'_, Result<()>> {
        let _ = (page, conditions);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser sets no conditions",
            ))
        })
    }
    /// Reads, sets or clears what `page`'s origin keeps; what it read, as
    /// JSON text from the page: for cookies an array of objects, each with
    /// `name` and `value` (the core hides values), else an object. Cookies
    /// are set for the page's own URL only.
    fn storage(&self, page: &PageId, op: StorageOp) -> BoxFuture<'_, Result<String>> {
        let _ = (page, op);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser keeps no storage",
            ))
        })
    }
    /// Profiles the page for `seconds`: where its time went, or where it
    /// allocated what is still alive.
    fn profile(
        &self,
        page: &PageId,
        kind: Profiling,
        seconds: u32,
    ) -> BoxFuture<'_, Result<Profile>> {
        let _ = (page, kind, seconds);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser makes no profiles",
            ))
        })
    }
    /// Runs `script` in the page's own world as the body of an async
    /// function; what it returns, as JSON text.
    fn eval(&self, page: &PageId, script: String) -> BoxFuture<'_, Result<String>> {
        let _ = (page, script);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this browser runs no scripts",
            ))
        })
    }
}

/// One sample of the computer and of process trees.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResourceSample {
    pub system: SystemLoad,
    /// One per root asked for, in order; `None` when that process is gone.
    pub trees: Vec<Option<Usage>>,
    /// One per root asked for, in order: the processes of its tree that
    /// are named in [`crate::no_prompts::PROMPT_PROGRAMS`] (editors and
    /// password prompts), which an agent's commands start only to
    /// wait for keys nobody can press (`docs/specs/stuck-commands.md`).
    pub prompting: Vec<Vec<Prompting>>,
}

/// A process in an agent's tree that waits for a person at a terminal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompting {
    pub pid: u32,
    /// Its program's name, as in [`crate::no_prompts::PROMPT_PROGRAMS`].
    pub name: String,
    /// CPU since the previous sample; 100 is one core.
    pub cpu_percent: u32,
}

/// Measures memory and CPU (`docs/specs/agent-resources.md`; implemented
/// by `ovra-resources`). Blocking: the core calls it on a blocking thread.
pub trait ResourceMonitor: Send + Sync + Debug {
    /// The computer's load and, for each pid in `roots`, the tree of that
    /// process and all its descendants. CPU is measured since the previous
    /// call.
    fn sample(&self, roots: &[u32]) -> ResourceSample;
    /// Ends `pid` if it is still in the tree of `root` and still runs
    /// `name` (a pid may have been reused); whether it did. Only for a
    /// [`Prompting`] process of an agent's own tree.
    fn stop(&self, root: u32, pid: u32, name: &str) -> bool;
    /// The computer's size, which does not change while Ovra runs; `None`
    /// where it cannot be read, and Ovra then counts on a small one.
    fn machine(&self) -> Option<Machine> {
        None
    }
}

/// How big the computer is: what decides how many agents fit at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    /// Logical cores.
    pub cpus: u32,
    pub memory_total_bytes: u64,
}

/// The append-only audit log (`docs/specs/security.md`; stored by
/// `ovra-store` from task 4.E).
pub trait AuditLog: Send + Sync + Debug {
    fn append(
        &self,
        project: &ProjectId,
        session: Option<&SessionId>,
        event: AuditEvent,
    ) -> Result<AuditEntry>;
    /// Up to `limit` entries of `project` in `range`, the first in its
    /// order.
    fn list(&self, project: &ProjectId, range: AuditRange, limit: usize)
    -> Result<Vec<AuditEntry>>;
}

/// Tokens in the OS keychain, each bound to one project, host and header
/// (`docs/specs/secrets.md`; implemented by `ovra-secrets`). Calls may
/// block on the keychain.
pub trait Secrets: Send + Sync + Debug {
    /// Whether values can be stored, and where.
    fn status(&self) -> SecretStoreStatus;
    /// The project's secrets without values, by name.
    fn list(&self, project: &ProjectId) -> Result<Vec<SecretInfo>>;
    /// Stores or replaces a secret. The core has checked every field.
    /// `unavailable` without a keychain; never falls back to a file.
    fn set(&self, project: &ProjectId, secret: SecretInfo, value: SecretValue) -> Result<()>;
    /// `not_found` if the project has no such secret.
    fn remove(&self, project: &ProjectId, name: &str) -> Result<()>;
    /// Removes every secret of a project the person removes.
    fn remove_project(&self, project: &ProjectId) -> Result<()>;
    /// The value, for the netproxy and the audit log's redaction: no
    /// protocol method reaches it.
    fn value(&self, project: &ProjectId, name: &str) -> Result<SecretValue>;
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

/// A session as kept between core runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSession {
    pub info: SessionInfo,
    /// The agent's own id for the conversation (Claude Code's session id).
    pub agent_session: Option<String>,
}

/// Keeps agent sessions and their transcripts across restarts (implemented
/// by `ovra-store`). The core keeps working when a call fails.
pub trait SessionStore: Send + Sync + Debug {
    /// Every kept session, oldest first, with at most the last
    /// `max_messages` messages of its transcript.
    fn load(&self, max_messages: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>>;
    /// Adds a session or replaces its metadata.
    fn save(&self, session: &StoredSession) -> Result<()>;
    /// Adds a message to the end of a saved session's transcript.
    fn append(&self, session: &SessionId, message: &AgentMessage) -> Result<()>;
    /// How many messages `session`'s transcript has; 0 for none or an
    /// unknown session.
    fn count(&self, session: &SessionId) -> Result<u64>;
    /// `session`'s messages after its first `skip`, at most `take`, oldest
    /// first: the core keeps only a transcript's end in memory and reads the
    /// rest from here.
    fn messages(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>>;
    /// Like [`Self::messages`], but only the texts among them
    /// ([`AgentMessage::UserText`], [`AgentMessage::AssistantText`]): what
    /// the history search reads, without the tool output around it.
    fn texts(&self, session: &SessionId, skip: u64, take: usize) -> Result<Vec<AgentMessage>>;
    /// Forgets a session and its transcript.
    fn remove(&self, session: &SessionId) -> Result<()>;
    /// The orchestration state (tasks, review items, boards, Coordinator
    /// conversations) as the core last saved it: JSON parts by key, which
    /// the store keeps as they are; empty if none.
    fn load_orchestration(&self) -> Result<Vec<(String, String)>>;
    /// Replaces the `changed` parts of the saved orchestration state and
    /// drops the `gone` ones, all at once.
    fn save_orchestration(&self, changed: &[(String, String)], gone: &[String]) -> Result<()>;
    /// Direct mode's state (baselines, which files are the agents',
    /// checkpoints) as the core last saved it, a JSON document the store
    /// keeps as is; `None` if none.
    fn load_direct(&self) -> Result<Option<String>>;
    /// Replaces the saved direct-mode state.
    fn save_direct(&self, json: &str) -> Result<()>;
}

/// Which IDE tools a session gets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolRole {
    Coordinator,
    Worker,
}

/// Answers the calls an agent's script makes (`docs/specs/code-mode.md`):
/// a tool's name and its keyword arguments as a JSON object.
pub trait CodeHost: Send + Sync {
    /// The tool's answer as JSON, or why it failed.
    fn call<'a>(
        &'a self,
        name: &'a str,
        arguments: serde_json::Value,
    ) -> BoxFuture<'a, std::result::Result<serde_json::Value, String>>;
}

/// How far one script may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodeLimits {
    /// The script's own run time, without the time inside calls.
    pub time: Duration,
    /// Calls to the host.
    pub calls: usize,
    /// Bytes of memory, where the platform can hold a process to it.
    pub memory: u64,
}

/// What a script ended with.
#[derive(Debug, Clone, PartialEq)]
pub struct CodeOutcome {
    /// The value of its last expression, or its error as Python shows it.
    pub result: std::result::Result<serde_json::Value, String>,
    /// What it printed.
    pub printed: String,
}

/// Runs an agent's script, its calls going to a [`CodeHost`] (implemented
/// by `ovra-code-mode` with Monty in a worker process). The script reaches
/// nothing but `functions`.
pub trait CodeRunner: Send + Sync + Debug {
    fn run<'a>(
        &'a self,
        code: &'a str,
        functions: &'a [String],
        limits: CodeLimits,
        host: &'a dyn CodeHost,
    ) -> BoxFuture<'a, CodeOutcome>;
}

/// Answers the MCP messages an agent sends to Ovra's IDE tools (implemented
/// by `ovra-mcp-server`). Runtimes pass them through [`AgentHost::call_ide`].
pub trait IdeTools: Send + Sync + Debug {
    /// Answers one JSON-RPC message from `caller`; `None` for a notification.
    /// `core` is the core the session runs in, for the requests a tool makes.
    fn handle(
        &self,
        core: crate::Core,
        caller: ToolCaller,
        message: serde_json::Value,
    ) -> BoxFuture<'_, Option<serde_json::Value>>;
}

/// The session behind an IDE tool call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCaller {
    pub session: SessionId,
    pub project: ProjectId,
    pub role: ToolRole,
}

/// A worktree made for an isolated session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    pub path: PathBuf,
    pub branch: String,
    /// The commit it started from.
    pub base: String,
}

/// A file of a tree, as [`Worktrees::read`] finds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeFile {
    pub size: u64,
    /// `None` when the file is larger than asked for.
    pub bytes: Option<Vec<u8>>,
}

/// One changed file between a base commit and a working tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Delta {
    pub path: String,
    pub kind: ChangeKind,
    /// The old path of a rename.
    pub from: Option<String>,
    pub additions: u32,
    pub deletions: u32,
    /// Names the content of the new side (empty for a deletion): equal
    /// versions mean equal content and mode. Review fingerprints use it.
    pub version: String,
}

/// Git worktrees, snapshots and diffs for review (implemented by
/// `ovra-worktree`; ADR 0005). Directories are absolute; paths are relative
/// to them and already validated.
pub trait Worktrees: Send + Sync + Debug {
    /// Records the working tree of `dir`, uncommitted and untracked files
    /// included (ignored files excluded), as a commit, without touching HEAD,
    /// the index or the stash. Returns the commit id.
    fn snapshot(&self, dir: PathBuf) -> BoxFuture<'_, Result<String>>;
    /// Adds a worktree of the repository at `root` at `dir`, on a new
    /// `branch` that starts at `base`.
    fn create(
        &self,
        root: PathBuf,
        dir: PathBuf,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<WorktreeInfo>>;
    /// Files that differ between `base` and the working tree of `dir`.
    fn changes(&self, dir: PathBuf, base: String) -> BoxFuture<'_, Result<Vec<Delta>>>;
    /// The working tree of `dir` as it is now, for `diff` and `patches`
    /// right away. Unlike a snapshot it is not kept: `git gc` may drop it.
    fn look(&self, dir: PathBuf) -> BoxFuture<'_, Result<String>>;
    /// The regular file at `path` in `tree` (a snapshot or look of `dir`'s
    /// repository), as git stores it: never read from the working tree, so
    /// no link on disk is followed. `None` where `tree` has no regular file
    /// there (nothing, a folder, a symlink, a submodule). Its bytes only up
    /// to `max`; a larger file comes with its size alone.
    fn read(
        &self,
        dir: PathBuf,
        tree: String,
        path: RelPath,
        max: u64,
    ) -> BoxFuture<'_, Result<Option<TreeFile>>>;
    /// The files of `dir`'s repository that run code or change what git
    /// does and that no review diff shows: its config, `info/attributes`
    /// and `info/exclude`, and the hooks folder (`core.hooksPath`, or
    /// `.git/hooks`). Compared at review time with what they were when the
    /// session started (SEC-5).
    fn git_files(&self, dir: PathBuf) -> BoxFuture<'_, Result<GitFiles>>;
    /// Files that differ between two commits (snapshots) or looks of the
    /// repository at `dir`; the working tree is not read.
    fn diff(&self, dir: PathBuf, from: String, to: String) -> BoxFuture<'_, Result<Vec<Delta>>>;
    /// The unified diff of `paths`, `base` to the working tree, in one
    /// piece (one call however many files: reviews can be large).
    fn patch(
        &self,
        dir: PathBuf,
        base: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<String>>;
    /// The unified diff of each of `paths` between two commits or looks,
    /// by path (empty without changes), from one diff.
    fn patches(
        &self,
        dir: PathBuf,
        from: String,
        to: String,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<BTreeMap<String, String>>>;
    /// Puts `paths` back as they are in `base` (deleting files `base` lacks).
    fn restore(&self, dir: PathBuf, base: String, paths: Vec<RelPath>)
    -> BoxFuture<'_, Result<()>>;
    /// Takes one hunk back out of the working tree of `dir`: `hunk` is a
    /// hunk of the diff of `path` from `base` to the working tree (with
    /// three lines of context), and the lines it covers go back to its old
    /// side. Refused (`Conflict`) when the file no longer holds the hunk's
    /// new side at its lines, when `base` does not hold its old side there
    /// (the hunk is stale), when `path` is not a plain file (a folder, a
    /// symlink, a file under a symlinked folder) here or in `base`, and
    /// for a file that is not UTF-8.
    fn revert_hunk(
        &self,
        dir: PathBuf,
        base: String,
        path: RelPath,
        hunk: Hunk,
    ) -> BoxFuture<'_, Result<()>>;
    /// Writes `paths` as they are in `tree` (a snapshot or look of a
    /// worktree of the same repository: what the person reviewed, not what
    /// is on disk by now) into `into`. A file in `into` that no longer
    /// matches `base` is skipped and returned as a conflict, unless it
    /// already matches `tree` (another worker's identical version was kept).
    fn apply(
        &self,
        tree: String,
        base: String,
        into: PathBuf,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Vec<String>>>;
    /// Writes `paths` as they are in `tree` (as for `apply`) into `into`
    /// whatever `into` holds now: the person chose the worker's version.
    /// `into` is snapshotted first so this can be undone with `restore`.
    /// Paths that cannot be written safely (a folder, a symlink) are
    /// skipped.
    fn take(
        &self,
        tree: String,
        into: PathBuf,
        paths: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Taken>>;
    /// Commits exactly `paths` in `dir` with `message`; returns the commit id.
    fn commit(
        &self,
        dir: PathBuf,
        paths: Vec<RelPath>,
        message: String,
    ) -> BoxFuture<'_, Result<String>>;
    /// Removes the worktree at `dir` from the repository at `root`. Its
    /// branch is kept. Refused (`Conflict`, naming them) while it holds
    /// ignored files outside ignored folders, such as a `.env`: those are
    /// in no snapshot and would be lost. Files in `included` (from
    /// [`Worktrees::include`]) do not count while they still have the size
    /// and hash they were copied with: the original is in the main checkout.
    fn remove(
        &self,
        root: PathBuf,
        dir: PathBuf,
        included: Vec<IncludedFile>,
    ) -> BoxFuture<'_, Result<()>>;
    /// Copies the ignored files and folders that `root`'s `.worktreeinclude`
    /// lists from the main checkout at `root` into the new worktree at
    /// `dir` (`docs/specs/worktree-setup.md`): never through a symlink,
    /// never under `.git`, never outside `dir`; folders only as
    /// copy-on-write clones, plain copies up to a total cap. Nothing to do
    /// without the file.
    fn include(&self, root: PathBuf, dir: PathBuf) -> BoxFuture<'_, Result<Included>>;
    /// The size of `dir` on disk, walking for at most `budget`.
    fn usage(&self, dir: PathBuf, budget: Duration) -> BoxFuture<'_, Result<DiskUsage>>;
    /// Readies the folder in the project at `root` that holds its tasks'
    /// copies (`docs/specs/copies-in-project.md`): `<root>/.ovra-copies`,
    /// kept out of git, Spotlight and Time Machine. `None`: copies stay in
    /// Ovra's data folder (a project a cloud service syncs, or whose
    /// `.git` is not its own folder).
    fn copies_dir(&self, _root: PathBuf) -> BoxFuture<'_, Result<Option<PathBuf>>> {
        Box::pin(async { Ok(None) })
    }
    /// Removes the build output in the worktree at `dir`: ignored folders
    /// only a build makes (`target`, `.build`), never what `included`
    /// copied in, never through a link. Answers the folders removed.
    fn drop_built(
        &self,
        _dir: PathBuf,
        _included: Vec<IncludedFile>,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    /// `git worktree lock` of the worktree at `dir` in the repository at
    /// `root`, so the person's `git worktree prune` or `remove` leaves it.
    /// Locking a locked worktree again is fine.
    fn lock(&self, root: PathBuf, dir: PathBuf, reason: String) -> BoxFuture<'_, Result<()>>;
    /// Undoes [`Worktrees::lock`]; an unlocked worktree is fine.
    fn unlock(&self, root: PathBuf, dir: PathBuf) -> BoxFuture<'_, Result<()>>;
    /// Hands the worktree at `dir`, made ahead with no task
    /// (`docs/specs/ready-copy.md`), to a task: its branch `from`, which
    /// must be what it has checked out, and its index and tracked files
    /// are reset to `base`, a snapshot of the repository at `root`, then
    /// the branch is renamed to `branch`, which must not exist. Ignored
    /// and untracked files stay; no hook runs.
    fn reuse(
        &self,
        root: PathBuf,
        dir: PathBuf,
        from: String,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (root, dir, from, branch, base);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "a worktree cannot be reused here",
            ))
        })
    }
    /// Bytes free for Ovra on the volume that holds `dir`, which exists;
    /// a new worktree waits while it is low (`docs/specs/worktree-setup.md`).
    /// `Unavailable` where it cannot be asked, which waits for nothing.
    fn free_space(&self, dir: PathBuf) -> BoxFuture<'_, Result<u64>> {
        let _ = dir;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "free disk space is not known here",
            ))
        })
    }
    /// Lets go of every snapshot of the repository at `root` (its main
    /// checkout and its worktrees) except those in `keep`, so that git can
    /// collect them. The core calls it when reviews no longer need them.
    fn prune_snapshots(&self, root: PathBuf, keep: Vec<String>) -> BoxFuture<'_, Result<()>>;
    /// Commits the changes from `start` to `reviewed` on top of `base`
    /// (commits of the repository at `root`) without a working tree: a
    /// three-way merge with `start` as the merge base, so what both hold
    /// (the person's uncommitted work in a worker's start snapshot) drops
    /// out. The commit has `base` as its only parent, `message`, and
    /// `author` (`None`: the person's `user.name` and `user.email`); no
    /// hooks run, and it is signed when the person's config says so.
    fn pick(
        &self,
        root: PathBuf,
        base: String,
        start: String,
        reviewed: String,
        message: String,
        author: Option<CommitAuthor>,
    ) -> BoxFuture<'_, Result<Picked>>;
    /// Deletes a worker's `branch` in the repository at `root`. Refused
    /// (`Conflict`) while it has commits that are neither in `base` nor in
    /// HEAD. A branch that is already gone is fine.
    fn delete_branch(
        &self,
        root: PathBuf,
        branch: String,
        base: String,
    ) -> BoxFuture<'_, Result<()>>;
    /// Merges the changes from `base` to `main` into those from `base` to
    /// `mine` (commits of the repository at `root`, `mine` a snapshot of a
    /// worker's worktree): `git merge-tree` with `base` as the merge base,
    /// no hooks (`docs/specs/main-moved.md`). The result is a commit on
    /// `main`; a file both sides changed in the same place holds conflict
    /// markers there and is listed.
    fn merge(
        &self,
        root: PathBuf,
        base: String,
        mine: String,
        main: String,
    ) -> BoxFuture<'_, Result<Merged>> {
        let _ = (root, base, mine, main);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "updating a worktree from the project is not available here",
            ))
        })
    }
    /// Merges `from` (a local branch, or a remote one as `origin/x`) into
    /// the local branch `into` of the repository at `root`
    /// (`docs/specs/task-git.md`): `git merge-tree` of their heads, no
    /// hooks. Clean, the merge commit is made, as the person (signed when
    /// their config says so), with `message` and the two heads as parents;
    /// no branch moves. With conflicts nothing is committed.
    fn merge_branches(
        &self,
        root: PathBuf,
        into: String,
        from: String,
        message: String,
    ) -> BoxFuture<'_, Result<BranchMerge>> {
        let _ = (root, into, from, message);
        Box::pin(async { Err(no_branch_merges()) })
    }
    /// Commits `tree` (a merged tree from [`Worktrees::merge_branches`])
    /// with each of `paths` as it is in `resolved` (a snapshot of a
    /// worktree of the same repository; a path it lacks is deleted), as
    /// the person, with `parents`. Refused (`Conflict`, naming them) while
    /// one of them still holds a line that starts with `<<<<<<<` or
    /// `>>>>>>>`.
    fn commit_resolved(&self, root: PathBuf, resolve: Resolve) -> BoxFuture<'_, Result<String>> {
        let _ = (root, resolve);
        Box::pin(async { Err(no_branch_merges()) })
    }
    /// Moves the local branch `branch` from `old` to `new`, a commit that
    /// holds `old`. When the main checkout at `root` has it checked out,
    /// as `git merge --ff-only` there without hooks: refused (`Conflict`)
    /// when that would overwrite uncommitted changes. Refused when another
    /// worktree has it checked out or it is no longer at `old`.
    fn advance(
        &self,
        root: PathBuf,
        branch: String,
        old: String,
        new: String,
    ) -> BoxFuture<'_, Result<()>> {
        let _ = (root, branch, old, new);
        Box::pin(async { Err(no_branch_merges()) })
    }
}

fn no_branch_merges() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "merging branches is not available here",
    )
}

/// What [`Worktrees::merge_branches`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchMerge {
    /// The head of `into` it merged into.
    pub into: String,
    /// The head of `from` it merged.
    pub from: String,
    pub outcome: MergeOutcome,
}

/// How a [`BranchMerge`] ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MergeOutcome {
    /// `from` is in `into` already: nothing to do.
    UpToDate,
    /// The merge commit's id.
    Commit(String),
    /// Nothing was committed: the merged tree, with conflict markers in
    /// the files of `conflicts` (relative to the repository's top) that
    /// `whole` does not list (as [`Merged::whole`]).
    Conflicts {
        tree: String,
        conflicts: Vec<String>,
        whole: Vec<String>,
    },
}

/// What [`Worktrees::commit_resolved`] commits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolve {
    pub tree: String,
    pub resolved: String,
    pub paths: Vec<RelPath>,
    pub parents: Vec<String>,
    pub message: String,
}

/// What [`Worktrees::git_files`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitFiles {
    /// The hooks folder relative to the top of the working tree, when
    /// `core.hooksPath` points inside it (`.husky`): its files are in the
    /// diff and marked protected.
    pub hooks_in_tree: Option<String>,
    /// A version of each file (its content, mode or link target), by the
    /// name the review shows: `.git/config`, `.git/hooks/pre-commit`, or
    /// the path itself for a hooks folder outside the repository.
    pub files: BTreeMap<String, String>,
}

impl GitFiles {
    /// What separates a version from the plain `file <hash>` an earlier
    /// build saved for the same file, when it reads only part of it (the
    /// repository's config without Ovra's own branches): `<version>` +
    /// this + `<plain>`.
    pub const EARLIER: &'static str = " ~ ";

    /// Whether `now` is the same version as `was`: the part read, or for a
    /// version an earlier build saved, the plain one.
    pub fn same(was: &str, now: &str) -> bool {
        match now.split_once(Self::EARLIER) {
            None => was == now,
            Some((read, plain)) => was
                .split_once(Self::EARLIER)
                .map_or(was == plain, |(r, _)| r == read),
        }
    }
}

/// One file [`Worktrees::include`] copied, as it was copied, or one folder
/// it cloned whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IncludedFile {
    /// Relative to the worktree, `/`-separated; a folder's ends in `/`.
    pub path: String,
    /// A folder's: of the files cloned into it.
    pub bytes: u64,
    /// Names the content (a hash): equal hashes mean equal content. Empty
    /// for a folder: its files are build output nobody wrote by hand, so
    /// nothing reads them back.
    pub hash: String,
}

/// What [`Worktrees::include`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Included {
    /// Files copied or cloned, and folders cloned (one entry each, not
    /// one per file in them).
    pub copied: Vec<IncludedFile>,
    /// Lines and paths left out, each with why, for the setup log.
    pub skipped: Vec<SkippedInclude>,
}

/// A path [`Worktrees::include`] did not copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkippedInclude {
    pub path: String,
    /// In words for people: "a symlink", "a folder, and this volume cannot
    /// clone", "over the 256 MiB for plain copies".
    pub reason: String,
}

/// Who a [`Worktrees::pick`] commit is by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitAuthor {
    pub name: String,
    pub email: String,
}

/// What [`Worktrees::pick`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Picked {
    /// The new commit's id.
    Commit(String),
    /// Nothing was committed: these files (relative to the repository's
    /// top) changed on both sides.
    Conflicts(Vec<String>),
}

/// What [`Worktrees::merge`] made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Merged {
    /// The merged commit, its parent `main`.
    pub commit: String,
    /// Files (relative to the repository's top) both sides changed in the
    /// same place.
    pub conflicts: Vec<String>,
    /// Those of `conflicts` that hold no markers: a binary file, or one
    /// side deleted it. The merge kept one side whole.
    pub whole: Vec<String>,
}

/// What [`Worktrees::take`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// A snapshot of `into` from just before: `restore` from it undoes.
    pub undo: String,
    /// A snapshot of `into` right after writing, to tell later edits from
    /// the take.
    pub after: String,
    /// Paths left as they were.
    pub skipped: Vec<String>,
}

/// An open pull request the signed-in person opened ([`Forge::my_pulls`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MyPull {
    pub number: u64,
    /// The commit its branch is at.
    pub head: String,
    /// The repository it is in, `HOST/OWNER/REPO`.
    pub repo: String,
    /// The head commit's checks.
    pub checks: Vec<PrCheck>,
}

/// Pushes and pull requests with the person's installed `gh` and `git`
/// (implemented by `ovra-forge`; ADR 0010, `docs/specs/pr-flow.md`). The
/// only service that starts processes using the person's GitHub login: it
/// never reads their credentials, passes remotes by name and removes the
/// user part of any URL in what it reports. `root` is the project root.
pub trait Forge: Send + Sync + Debug {
    /// Whether `gh` is installed and signed in for `remote`'s host.
    fn status(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<GhStatus>>;
    /// `git fetch <remote> <branch>`; returns the commit it is at.
    fn fetch(&self, root: PathBuf, remote: String, branch: String)
    -> BoxFuture<'_, Result<String>>;
    /// `git ls-remote --heads`: the branches of `remote` under `prefix`
    /// (such as `claude/`), each with the commit it is at. Only reads.
    fn heads(
        &self,
        root: PathBuf,
        remote: String,
        prefix: String,
    ) -> BoxFuture<'_, Result<Vec<(String, String)>>> {
        let _ = (root, remote, prefix);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this forge lists no branches",
            ))
        })
    }
    /// The message of `commit`, which a `fetch` brought in. Only reads.
    fn message(&self, root: PathBuf, commit: String) -> BoxFuture<'_, Result<String>> {
        let _ = (root, commit);
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this forge reads no commits",
            ))
        })
    }
    /// Pushes `commit` to `refs/heads/<branch>` on `remote`, never forced
    /// and without hooks. Refused (`Conflict`) unless the remote branch is
    /// at `expect` now (`None`: it does not exist yet).
    fn push(
        &self,
        root: PathBuf,
        remote: String,
        commit: String,
        branch: String,
        expect: Option<String>,
    ) -> BoxFuture<'_, Result<()>>;
    /// `gh pr create` from a pushed branch, in the repository the remote's
    /// URL names (`PrInfo::repo`).
    fn create(&self, root: PathBuf, draft: PrDraft) -> BoxFuture<'_, Result<PrInfo>>;
    /// The open pull request from `branch` of the repository `remote`'s
    /// URL names (not from a fork), if there is one: what a `create` that
    /// failed or timed out after GitHub opened it left behind.
    fn find(
        &self,
        root: PathBuf,
        remote: String,
        branch: String,
    ) -> BoxFuture<'_, Result<Option<PrInfo>>>;
    /// `gh pr view`: state and checks of pull request `number` of `repo`
    /// (`HOST/OWNER/REPO`, as `create` answered).
    fn view(&self, root: PathBuf, repo: String, number: u64) -> BoxFuture<'_, Result<PrStatus>>;
    /// The failed steps' log of workflow run `run` of `repo`: its last 200
    /// lines, at most 32 KiB.
    fn failed_log(&self, root: PathBuf, repo: String, run: u64) -> BoxFuture<'_, Result<String>>;
    /// Open issues of the repository `remote`'s URL names, newest first,
    /// 30 at most; with `label`, only those that have it. Only reads.
    fn issues(
        &self,
        root: PathBuf,
        remote: String,
        label: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<IssueSummary>>>;
    /// Open pull requests of that repository that the signed-in person
    /// opened (`--author @me`), 30 at most, with their checks. Only reads:
    /// event schedules look at them (ADR 0017).
    fn my_pulls(&self, root: PathBuf, remote: String) -> BoxFuture<'_, Result<Vec<MyPull>>>;
    /// Issue `number` of that repository: its body, then its latest
    /// comments, 15 KiB of text at most. Only reads.
    fn issue(&self, root: PathBuf, remote: String, number: u64) -> BoxFuture<'_, Result<Issue>>;
    /// `git clone` of `url` into `dest`, a folder this call makes (`Conflict`
    /// when something is there already). Runs the person's own git and
    /// sign-in, but no hook, no submodule and no transport other than https
    /// and ssh. Emits `projects.clone_progress` for `id` through `sink`.
    /// When git fails or `cancel` fires it ends git and removes `dest`.
    fn clone_repo(
        &self,
        id: CloneId,
        url: String,
        dest: PathBuf,
        sink: EventSink,
        cancel: CloneCancel,
    ) -> BoxFuture<'_, Result<()>>;
}

/// Stops a running clone (`projects.clone_cancel`); clones share one flag.
#[derive(Debug, Clone)]
pub struct CloneCancel(Arc<tokio::sync::watch::Sender<bool>>);

impl Default for CloneCancel {
    fn default() -> Self {
        Self(Arc::new(tokio::sync::watch::channel(false).0))
    }
}

impl CloneCancel {
    pub fn cancel(&self) {
        self.0.send_replace(true);
    }

    pub fn is_cancelled(&self) -> bool {
        *self.0.borrow()
    }

    /// Resolves once `cancel` was called.
    pub async fn cancelled(&self) {
        let mut seen = self.0.subscribe();
        // The sender lives in `self`, so this waits until it is set.
        let _ = seen.wait_for(|set| *set).await;
    }
}

/// The git panel's operations on a project's main checkout (implemented by
/// `ovra-worktree`, `docs/specs/git-panel.md`). `root` is the project root,
/// absolute; paths are relative to it and already validated. Every call
/// runs the git command line with the person's config, but never a file
/// monitor, an external diff or textconv driver, or a terminal prompt.
pub trait GitService: Send + Sync + Debug {
    /// `git --version`, for the setup check: `None` when git is not
    /// installed.
    fn version(&self) -> BoxFuture<'_, Result<Option<String>>>;
    /// `None` when `root` is not in a git repository.
    fn status(&self, root: PathBuf) -> BoxFuture<'_, Result<Option<RepoStatus>>>;
    /// `git init` in `root`, nothing more: no commit, no remote. `Conflict`
    /// when `root` is already in a repository or has a `.git` of its own;
    /// finding that out never reads the folder's files.
    fn init(&self, root: PathBuf) -> BoxFuture<'_, Result<()>>;
    fn stage(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    fn unstage(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    /// Applies `hunk` (from [`GitService::diff`] of `path`) to the index,
    /// or with `unstage` takes it out; `Conflict` when it no longer applies.
    fn stage_hunk(
        &self,
        root: PathBuf,
        path: RelPath,
        hunk: Hunk,
        unstage: bool,
    ) -> BoxFuture<'_, Result<()>>;
    /// Unstaged changes of `paths` back to the index version; untracked
    /// files deleted. The core snapshots the working tree first.
    fn discard(&self, root: PathBuf, paths: Vec<RelPath>) -> BoxFuture<'_, Result<()>>;
    fn commit(
        &self,
        root: PathBuf,
        message: String,
        amend: bool,
    ) -> BoxFuture<'_, Result<Committed>>;
    fn branches(&self, root: PathBuf) -> BoxFuture<'_, Result<Vec<BranchInfo>>>;
    fn switch(&self, root: PathBuf, branch: String) -> BoxFuture<'_, Result<()>>;
    /// Stops a [`GitService::commit`], [`GitService::switch`] or switching
    /// [`GitService::create_branch`] running in `root`, with everything it
    /// started; that call answers `Conflict`.
    fn cancel(&self, root: PathBuf) -> BoxFuture<'_, Result<()>>;
    fn create_branch(&self, root: PathBuf, name: String, switch: bool)
    -> BoxFuture<'_, Result<()>>;
    fn diff(&self, root: PathBuf, path: RelPath, staged: bool) -> BoxFuture<'_, Result<FileDiff>>;
    fn show(&self, root: PathBuf, path: RelPath, rev: GitRev)
    -> BoxFuture<'_, Result<GitFileText>>;
    fn blame(&self, root: PathBuf, path: RelPath) -> BoxFuture<'_, Result<Blame>>;
    fn log(&self, root: PathBuf, limit: u32) -> BoxFuture<'_, Result<Vec<CommitInfo>>>;
    /// `ORIG_HEAD..HEAD`, as `git.pulled` describes it.
    fn pulled(&self, root: PathBuf) -> BoxFuture<'_, Result<Pulled>>;
    /// The commits of HEAD since `since` (seconds since the Unix epoch)
    /// that touch the project, newest first, merges left out, at most
    /// [`MAX_ACTIVITY_COMMITS`]; each with its changed files relative to
    /// `root`, at most [`MAX_ACTIVITY_FILES`]. Empty outside a repository
    /// or before the first commit.
    fn activity(&self, root: PathBuf, since: i64) -> BoxFuture<'_, Result<GitActivity>>;
    /// How HEAD stands next to the local branch `base`, read only: see
    /// [`Compared`]. `None` when `base` is no local branch or HEAD has no
    /// commit.
    fn compare(&self, root: PathBuf, base: String) -> BoxFuture<'_, Result<Option<Compared>>>;
    /// Where the current branch's upstream lives on a remote, as git's
    /// config says (`%(upstream:remotename)`, `%(upstream:remoteref)`);
    /// `None` without one, or when it is a local branch.
    fn upstream(&self, root: PathBuf) -> BoxFuture<'_, Result<Option<RemoteBranch>>>;
    /// Records that the upstream is at `commit` (already fetched), as
    /// `git fetch` would, and says where HEAD stands next to it. `Conflict`
    /// when the current branch's upstream is no longer `expect` (the person
    /// switched branches meanwhile) or its tracking ref moved while this ran.
    fn record_upstream(
        &self,
        root: PathBuf,
        expect: RemoteBranch,
        commit: String,
    ) -> BoxFuture<'_, Result<Recorded>>;
    /// `git merge --ff-only commit` with the person's hooks; `Conflict` when
    /// the upstream is no longer `expect`, it is no fast-forward or changes
    /// would be overwritten.
    fn fast_forward(
        &self,
        root: PathBuf,
        expect: RemoteBranch,
        commit: String,
    ) -> BoxFuture<'_, Result<()>>;
    /// Makes `remote`'s branch of the same name, just pushed at `commit`,
    /// the upstream of `branch`: records the tracking ref and git's config,
    /// as `git push -u` would. `Conflict` when `branch` is no longer the
    /// current branch or has an upstream already.
    fn set_upstream(
        &self,
        root: PathBuf,
        branch: String,
        remote: String,
        commit: String,
    ) -> BoxFuture<'_, Result<()>>;
}

/// The most commits [`GitService::activity`] returns.
pub const MAX_ACTIVITY_COMMITS: usize = 2_000;
/// The most files [`GitService::activity`] lists for one commit.
pub const MAX_ACTIVITY_FILES: usize = 1_000;

/// What [`GitService::activity`] found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GitActivity {
    pub commits: Vec<CommitStat>,
    /// More commits than [`MAX_ACTIVITY_COMMITS`] were made since then.
    pub truncated: bool,
}

/// The most commits [`GitService::compare`] lists.
pub const MAX_COMPARED_COMMITS: usize = 20;
/// The most files [`GitService::compare`] lists.
pub const MAX_COMPARED_FILES: usize = 40;

/// What [`GitService::compare`] found: HEAD next to a local branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Compared {
    /// Commits HEAD has that the branch lacks, and the reverse.
    pub ahead: u32,
    pub behind: u32,
    /// HEAD's own commits, newest first, at most [`MAX_COMPARED_COMMITS`].
    pub commits: Vec<CommitInfo>,
    /// The files HEAD changed since the two parted, relative to `root`, at
    /// most [`MAX_COMPARED_FILES`].
    pub files: Vec<String>,
    /// Files left out after [`MAX_COMPARED_FILES`].
    pub more_files: u32,
}

/// One commit of [`GitActivity`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommitStat {
    /// Author time, seconds since the Unix epoch.
    pub time: i64,
    pub files: Vec<CommitFile>,
}

/// A branch on a remote: `git push <remote> HEAD:<branch>` reaches it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteBranch {
    pub remote: String,
    pub branch: String,
}

/// Where HEAD stands next to a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Ancestry {
    /// HEAD is that commit, or has it: nothing to get.
    Has,
    /// The commit has HEAD and more: a fast-forward gets it.
    #[default]
    Behind,
    /// Both have commits the other lacks.
    Diverged,
}

/// What [`GitService::record_upstream`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Recorded {
    pub ancestry: Ancestry,
    /// Whether the tracking ref was somewhere else before.
    pub moved: bool,
}

/// Placeholder for services a front end has not wired in.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Unavailable(pub(crate) &'static str);

impl Unavailable {
    fn err<T>(&self) -> Result<T> {
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("{} is not available in this build", self.0),
        ))
    }
}

impl Unavailable {
    fn later<T: Send + 'static>(&self) -> BoxFuture<'static, Result<T>> {
        let result = self.err();
        Box::pin(async move { result })
    }
}

impl CodeRunner for Unavailable {
    fn run<'a>(
        &'a self,
        _: &'a str,
        _: &'a [String],
        _: CodeLimits,
        _: &'a dyn CodeHost,
    ) -> BoxFuture<'a, CodeOutcome> {
        let error = format!("{} is not available in this build", self.0);
        Box::pin(async move {
            CodeOutcome {
                result: Err(error),
                printed: String::new(),
            }
        })
    }
}

impl GitService for Unavailable {
    fn version(&self) -> BoxFuture<'_, Result<Option<String>>> {
        self.later()
    }
    fn status(&self, _: PathBuf) -> BoxFuture<'_, Result<Option<RepoStatus>>> {
        self.later()
    }
    fn init(&self, _: PathBuf) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn stage(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn unstage(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn stage_hunk(&self, _: PathBuf, _: RelPath, _: Hunk, _: bool) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn discard(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn commit(&self, _: PathBuf, _: String, _: bool) -> BoxFuture<'_, Result<Committed>> {
        self.later()
    }
    fn branches(&self, _: PathBuf) -> BoxFuture<'_, Result<Vec<BranchInfo>>> {
        self.later()
    }
    fn switch(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn cancel(&self, _: PathBuf) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn create_branch(&self, _: PathBuf, _: String, _: bool) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn diff(&self, _: PathBuf, _: RelPath, _: bool) -> BoxFuture<'_, Result<FileDiff>> {
        self.later()
    }
    fn show(&self, _: PathBuf, _: RelPath, _: GitRev) -> BoxFuture<'_, Result<GitFileText>> {
        self.later()
    }
    fn blame(&self, _: PathBuf, _: RelPath) -> BoxFuture<'_, Result<Blame>> {
        self.later()
    }
    fn log(&self, _: PathBuf, _: u32) -> BoxFuture<'_, Result<Vec<CommitInfo>>> {
        self.later()
    }
    fn pulled(&self, _: PathBuf) -> BoxFuture<'_, Result<Pulled>> {
        self.later()
    }
    fn activity(&self, _: PathBuf, _: i64) -> BoxFuture<'_, Result<GitActivity>> {
        self.later()
    }
    fn compare(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Option<Compared>>> {
        self.later()
    }
    fn upstream(&self, _: PathBuf) -> BoxFuture<'_, Result<Option<RemoteBranch>>> {
        self.later()
    }
    fn record_upstream(
        &self,
        _: PathBuf,
        _: RemoteBranch,
        _: String,
    ) -> BoxFuture<'_, Result<Recorded>> {
        self.later()
    }
    fn fast_forward(&self, _: PathBuf, _: RemoteBranch, _: String) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn set_upstream(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
}

impl ProjectStore for Unavailable {
    fn list(&self) -> Result<Vec<Project>> {
        self.err()
    }
    fn add(&self, _: &Path) -> Result<Project> {
        self.err()
    }
    fn remove(&self, _: &ProjectId) -> Result<()> {
        self.err()
    }
    fn get(&self, _: &ProjectId) -> Result<Project> {
        self.err()
    }
    fn touch(&self, _: &ProjectId) -> Result<Project> {
        self.err()
    }
    fn state(&self, _: &ProjectId) -> Result<ProjectState> {
        self.err()
    }
    fn update_state(&self, _: &ProjectId, _: ProjectStatePatch) -> Result<()> {
        self.err()
    }
    fn set_trusted(&self, _: &ProjectId, _: Option<ProjectAgentConfig>) -> Result<Project> {
        self.err()
    }
    fn trusted_config(&self, _: &ProjectId) -> Result<Option<ProjectAgentConfig>> {
        self.err()
    }
    fn agent_settings(&self) -> Result<AgentSettings> {
        self.err()
    }
    fn set_agent_settings(&self, _: AgentSettings) -> Result<()> {
        self.err()
    }
    fn policy(&self, _: &ProjectId) -> Result<Policy> {
        self.err()
    }
    fn set_policy(&self, _: &ProjectId, _: &Policy) -> Result<()> {
        self.err()
    }
    fn allowlist(&self, _: &ProjectId) -> Result<Allowlist> {
        self.err()
    }
    fn set_allowlist(&self, _: &ProjectId, _: &Allowlist) -> Result<()> {
        self.err()
    }
    fn servers(&self, _: &ProjectId) -> Result<ServerPins> {
        self.err()
    }
    fn set_servers(&self, _: &ProjectId, _: &ServerPins) -> Result<()> {
        self.err()
    }
    fn groups(&self) -> Result<Groups> {
        self.err()
    }
    fn set_groups(&self, _: &Groups) -> Result<()> {
        self.err()
    }
    fn rename(&self, _: &ProjectId, _: &str) -> Result<Project> {
        self.err()
    }
    fn relocate(&self, _: &ProjectId, _: &Path) -> Result<Project> {
        self.err()
    }
}

impl FsService for Unavailable {
    fn stay_inside(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move { self.err() })
    }
    fn real_path(&self, _: String) -> BoxFuture<'_, Result<RealPath>> {
        Box::pin(async move { self.err() })
    }
    fn list_folders(&self, _: Option<PathBuf>) -> BoxFuture<'_, Result<FolderListing>> {
        Box::pin(async move { self.err() })
    }
    fn create_folder(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<PathBuf>> {
        Box::pin(async move { self.err() })
    }
    fn list_dir(&self, _: PathBuf, _: RelPath) -> BoxFuture<'_, Result<DirListing>> {
        Box::pin(async move { self.err() })
    }
    fn read_file(&self, _: PathBuf, _: RelPath) -> BoxFuture<'_, Result<FileContent>> {
        Box::pin(async move { self.err() })
    }
    fn read_part(
        &self,
        _: PathBuf,
        _: RelPath,
        _: u64,
        _: u64,
    ) -> BoxFuture<'_, Result<(Vec<u8>, u64)>> {
        Box::pin(async move { self.err() })
    }
    fn list_files(&self, _: PathBuf, _: u32, _: u32) -> BoxFuture<'_, Result<FileList>> {
        Box::pin(async move { self.err() })
    }
    fn search(
        &self,
        _: SearchId,
        _: PathBuf,
        _: SearchQuery,
        _: EventSink,
        _: SearchCancel,
    ) -> Result<()> {
        self.err()
    }
    fn write_file(
        &self,
        _: PathBuf,
        _: RelPath,
        _: String,
        _: Option<u64>,
    ) -> BoxFuture<'_, Result<u64>> {
        Box::pin(async move { self.err() })
    }
    fn create(&self, _: PathBuf, _: RelPath, _: bool) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn create_file(&self, _: PathBuf, _: RelPath, _: Vec<u8>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn rename(&self, _: PathBuf, _: RelPath, _: RelPath) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn copy(&self, _: PathBuf, _: RelPath, _: RelPath) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn trash(&self, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn watch(&self, _: ProjectId, _: PathBuf, _: EventSink) -> Result<()> {
        self.err()
    }
    fn unwatch(&self, _: &ProjectId) {}
}

impl Opener for Unavailable {
    fn open_default(&self, _: &Path, _: &RelPath) -> Result<()> {
        self.err()
    }
    fn open_with(&self, _: &Path, _: &RelPath, _: &Path) -> Result<()> {
        self.err()
    }
    fn open_in_editor(&self, _: &Path, _: &RelPath, _: Option<u32>) -> Result<()> {
        self.err()
    }
    fn open_url(&self, _: &str) -> Result<()> {
        self.err()
    }
    fn reveal(&self, _: &Path, _: &RelPath) -> Result<()> {
        self.err()
    }
}

impl RemoteAccess for Unavailable {
    fn status(&self) -> Result<RemoteStatus> {
        self.err()
    }
    fn enable(&self, _: crate::Core, _: Option<String>) -> Result<RemoteStatus> {
        self.err()
    }
    fn disable(&self) -> Result<RemoteStatus> {
        self.err()
    }
    fn start_pairing(&self) -> Result<Pairing> {
        self.err()
    }
    fn answer_pairing(&self, _: &str, _: bool) -> Result<()> {
        self.err()
    }
    fn devices(&self) -> Result<Vec<Device>> {
        self.err()
    }
    fn forget(&self, _: &str) -> Result<()> {
        self.err()
    }
}

impl RemoteHosts for Unavailable {
    fn list(&self) -> Result<Vec<RemoteHost>> {
        self.err()
    }
    fn prepare<'a>(&'a self, _: &'a Destination) -> BoxFuture<'a, Result<PreparedHost>> {
        Box::pin(async move { self.err() })
    }
    fn add<'a>(
        &'a self,
        _: &'a MachineName,
        _: &'a Destination,
        _: &'a DaemonPath,
        _: &'a [String],
    ) -> BoxFuture<'a, Result<RemoteHost>> {
        Box::pin(async move { self.err() })
    }
    fn remove(&self, _: &HostId) -> Result<()> {
        self.err()
    }
    fn rename(&self, _: &HostId, _: &MachineName) -> Result<RemoteHost> {
        self.err()
    }
}

impl Containers for Unavailable {
    fn watch(&self, _: &Path, _: Arc<dyn ContainerSink>) -> Result<()> {
        self.err()
    }
}

impl Attachments for Unavailable {
    fn folder(&self, _: &ProjectId) -> Option<PathBuf> {
        None
    }
    fn make_folder(&self, _: &ProjectId) -> Result<()> {
        self.err()
    }
    fn create(&self, _: &ProjectId, _: &RelPath, _: &[u8]) -> Result<()> {
        self.err()
    }
    fn is_plain(&self, _: &ProjectId, _: &RelPath) -> bool {
        false
    }
    fn read(&self, _: &ProjectId, _: &RelPath) -> Result<Vec<u8>> {
        self.err()
    }
    fn touch(&self, _: &ProjectId, _: &RelPath) -> Result<()> {
        self.err()
    }
    fn list(&self) -> Result<Vec<AttachmentFile>> {
        self.err()
    }
    fn remove(&self, _: &ProjectId, _: &[RelPath]) -> Result<()> {
        self.err()
    }
    fn adopt(&self, _: &ProjectId, _: &Path) -> Result<usize> {
        self.err()
    }
}

impl LongRuns for Unavailable {
    fn start(&self, _: &str, _: CommandLine, _: PathBuf, _: LongRunEnded) -> Result<()> {
        self.err()
    }
    fn tail(&self, _: &Path, _: usize) -> Result<(String, bool)> {
        self.err()
    }
    fn read_at(&self, _: &Path, _: u64, _: usize) -> Result<Vec<u8>> {
        self.err()
    }
    fn stop(&self, _: &str) {}
}

impl Debuggers for Unavailable {
    fn start(&self, _: &str, _: CommandLine, _: Arc<dyn DebugSink>) -> Result<()> {
        self.err()
    }
    fn request(
        &self,
        _: &str,
        _: &str,
        _: serde_json::Value,
    ) -> BoxFuture<'static, Result<serde_json::Value>> {
        let err = self.err();
        Box::pin(async move { err })
    }
    fn stop(&self, _: &str) {}
}

impl OnDevice for Unavailable {
    fn can(&self) -> BoxFuture<'_, OnDeviceCan> {
        Box::pin(async { OnDeviceCan::default() })
    }
    fn name_task(&self, _: NameAsk) -> BoxFuture<'_, Result<NamedTask>> {
        self.later()
    }
    fn listen(&self, _: EventSink) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn stop(&self) {}
}

impl PinnedFiles for Unavailable {
    fn get(&self, _: &Pinned) -> Result<Vec<u8>> {
        self.err()
    }
}

impl KeepAwake for Unavailable {
    fn set_awake(&self, awake: bool) -> Result<()> {
        if awake { self.err() } else { Ok(()) }
    }
}

impl Extensions for Unavailable {
    fn inspect(&self, _: &Path) -> Result<ExtFolder> {
        self.err()
    }
    fn inspect_draft(&self, _: &Path, _: &Path) -> Result<ExtFolder> {
        self.err()
    }
    fn add(&self, _: &Path, _: &str) -> Result<ExtFolder> {
        self.err()
    }
    fn list(&self) -> Vec<ExtListed> {
        Vec::new()
    }
    fn remove(&self, _: &str) -> Result<()> {
        self.err()
    }
    fn undo_remove(&self, _: &str) -> Result<()> {
        self.err()
    }
    fn accepted(&self) -> Result<crate::ext::Accepted> {
        Ok(crate::ext::Accepted::default())
    }
    fn set_accepted(&self, _: &crate::ext::Accepted) -> Result<()> {
        self.err()
    }
    fn read_plain(&self, _: &Path, _: &Path, _: &RelPath) -> Result<Vec<u8>> {
        self.err()
    }
    fn list_plain(
        &self,
        _: &Path,
        _: &RelPath,
    ) -> Result<Vec<(String, crate::protocol::fs::EntryKind)>> {
        self.err()
    }
    fn read_file(&self, _: &str, _: &RelPath) -> Result<Vec<u8>> {
        self.err()
    }
}

impl Databases for Unavailable {
    fn find<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<Vec<FoundDb>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
    fn schema<'a>(&'a self, _: &'a FoundDb, _: Option<&'a str>) -> BoxFuture<'a, Result<DbSchema>> {
        self.later()
    }
    fn run<'a>(
        &'a self,
        _: &'a FoundDb,
        _: &'a str,
        _: usize,
        _: bool,
    ) -> BoxFuture<'a, Result<DbRows>> {
        self.later()
    }
    fn snapshot<'a>(&'a self, _: &'a FoundDb, _: &'a Path) -> BoxFuture<'a, Result<u64>> {
        self.later()
    }
    fn restore<'a>(&'a self, _: &'a FoundDb, _: &'a Path) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn remove<'a>(&'a self, _: &'a Path) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn privileged<'a>(&'a self, _: &'a FoundDb) -> BoxFuture<'a, Result<bool>> {
        self.later()
    }
}

impl DesktopApps for Unavailable {
    fn ready(&self) -> Result<()> {
        self.err()
    }
    fn launch<'a>(
        &'a self,
        _: &'a DesktopAppId,
        _: &'a [String],
        _: &'a Path,
        _: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<DesktopKind>> {
        self.later()
    }
    fn snapshot<'a>(&'a self, _: &'a DesktopAppId) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn act<'a>(&'a self, _: &'a DesktopAppId, _: DesktopAction) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn screenshot<'a>(&'a self, _: &'a DesktopAppId) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn close(&self, _: &DesktopAppId) {}
}

impl Tunnels for Unavailable {
    fn open<'a>(
        &'a self,
        _: &'a TunnelId,
        _: u16,
        _: Box<dyn FnOnce() + Send>,
    ) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn close(&self, _: &TunnelId) {}
}

impl Simulators for Unavailable {
    fn find(&self) -> BoxFuture<'_, Result<SimFound>> {
        Box::pin(async { Ok(SimFound::default()) })
    }
    fn boot<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn shutdown<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn screen<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>> {
        self.later()
    }
    fn window<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn input<'a>(&'a self, _: &'a DeviceId, _: &'a SimInput) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn install_axe(&self) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn install<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a Path,
        _: &'a Path,
    ) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn launch<'a>(&'a self, _: &'a DeviceId, _: &'a str) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn type_password<'a>(
        &'a self,
        _: &'a DeviceId,
        _: (u16, u16),
        _: &'a SecretValue,
    ) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn logs<'a>(&'a self, _: &'a DeviceId, _: &'a SimLogQuery) -> BoxFuture<'a, Result<SimLogs>> {
        self.later()
    }
    fn crashes<'a>(&'a self, _: &'a DeviceId, _: u32) -> BoxFuture<'a, Result<Vec<SimCrash>>> {
        self.later()
    }
    fn tree<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<SimTree>> {
        self.later()
    }
    fn label_at<'a>(&'a self, _: &'a DeviceId, _: (u16, u16)) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn save_data<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a str,
        _: &'a Path,
        _: bool,
    ) -> BoxFuture<'a, Result<SavedAppData>> {
        self.later()
    }
    fn saved_data<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SavedAppData>>> {
        self.later()
    }
    fn restore_data<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a str,
        _: &'a Path,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn set<'a>(&'a self, _: &'a DeviceId, _: &'a SimSetting) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn profile<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a SimProfileQuery,
    ) -> BoxFuture<'a, Result<SimProfile>> {
        self.later()
    }
    fn follow<'a>(
        &'a self,
        _: &'a DeviceId,
    ) -> BoxFuture<'a, Result<tokio::sync::mpsc::Receiver<SimLogLine>>> {
        self.later()
    }
}

impl TerminalService for Unavailable {
    fn open(&self, _: PathBuf, _: TermSize, _: EventSink) -> Result<TerminalId> {
        self.err()
    }
    fn input(&self, _: &TerminalId, _: &str) -> Result<()> {
        self.err()
    }
    fn resize(&self, _: &TerminalId, _: TermSize) -> Result<()> {
        self.err()
    }
    fn close(&self, _: &TerminalId) -> Result<()> {
        self.err()
    }
    fn scrollback(&self, _: &TerminalId) -> Result<(String, u64)> {
        self.err()
    }
}

impl SessionStore for Unavailable {
    fn load(&self, _: usize) -> Result<Vec<(StoredSession, Vec<AgentMessage>)>> {
        Ok(Vec::new())
    }
    fn save(&self, _: &StoredSession) -> Result<()> {
        Ok(())
    }
    fn append(&self, _: &SessionId, _: &AgentMessage) -> Result<()> {
        Ok(())
    }
    fn count(&self, _: &SessionId) -> Result<u64> {
        Ok(0)
    }
    fn messages(&self, _: &SessionId, _: u64, _: usize) -> Result<Vec<AgentMessage>> {
        Ok(Vec::new())
    }
    fn texts(&self, _: &SessionId, _: u64, _: usize) -> Result<Vec<AgentMessage>> {
        Ok(Vec::new())
    }
    fn remove(&self, _: &SessionId) -> Result<()> {
        Ok(())
    }
    fn load_orchestration(&self) -> Result<Vec<(String, String)>> {
        Ok(Vec::new())
    }
    fn save_orchestration(&self, _: &[(String, String)], _: &[String]) -> Result<()> {
        Ok(())
    }
    fn load_direct(&self) -> Result<Option<String>> {
        Ok(None)
    }
    fn save_direct(&self, _: &str) -> Result<()> {
        Ok(())
    }
}

impl AuditLog for Unavailable {
    fn append(&self, _: &ProjectId, _: Option<&SessionId>, _: AuditEvent) -> Result<AuditEntry> {
        self.err()
    }
    fn list(&self, _: &ProjectId, _: AuditRange, _: usize) -> Result<Vec<AuditEntry>> {
        self.err()
    }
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

impl Worktrees for Unavailable {
    fn snapshot(&self, _: PathBuf) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn create(
        &self,
        _: PathBuf,
        _: PathBuf,
        _: String,
        _: String,
    ) -> BoxFuture<'_, Result<WorktreeInfo>> {
        Box::pin(async move { self.err() })
    }
    fn changes(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Vec<Delta>>> {
        Box::pin(async move { self.err() })
    }
    fn patch(&self, _: PathBuf, _: String, _: Vec<RelPath>) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn restore(&self, _: PathBuf, _: String, _: Vec<RelPath>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn revert_hunk(&self, _: PathBuf, _: String, _: RelPath, _: Hunk) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn apply(
        &self,
        _: String,
        _: String,
        _: PathBuf,
        _: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<Vec<String>>> {
        Box::pin(async move { self.err() })
    }
    fn commit(&self, _: PathBuf, _: Vec<RelPath>, _: String) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn remove(&self, _: PathBuf, _: PathBuf, _: Vec<IncludedFile>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn include(&self, _: PathBuf, _: PathBuf) -> BoxFuture<'_, Result<Included>> {
        self.later()
    }
    fn usage(&self, _: PathBuf, _: Duration) -> BoxFuture<'_, Result<DiskUsage>> {
        self.later()
    }
    fn lock(&self, _: PathBuf, _: PathBuf, _: String) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn unlock(&self, _: PathBuf, _: PathBuf) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn prune_snapshots(&self, _: PathBuf, _: Vec<String>) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn look(&self, _: PathBuf) -> BoxFuture<'_, Result<String>> {
        Box::pin(async move { self.err() })
    }
    fn read(
        &self,
        _: PathBuf,
        _: String,
        _: RelPath,
        _: u64,
    ) -> BoxFuture<'_, Result<Option<TreeFile>>> {
        Box::pin(async move { self.err() })
    }
    fn git_files(&self, _: PathBuf) -> BoxFuture<'_, Result<GitFiles>> {
        Box::pin(async move { self.err() })
    }
    fn diff(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<Vec<Delta>>> {
        Box::pin(async move { self.err() })
    }
    fn patches(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: Vec<RelPath>,
    ) -> BoxFuture<'_, Result<BTreeMap<String, String>>> {
        Box::pin(async move { self.err() })
    }
    fn take(&self, _: String, _: PathBuf, _: Vec<RelPath>) -> BoxFuture<'_, Result<Taken>> {
        Box::pin(async move { self.err() })
    }
    fn delete_branch(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { self.err() })
    }
    fn pick(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: String,
        _: String,
        _: Option<CommitAuthor>,
    ) -> BoxFuture<'_, Result<Picked>> {
        self.later()
    }
}

impl Forge for Unavailable {
    fn status(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<GhStatus>> {
        self.later()
    }
    fn fetch(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<String>> {
        self.later()
    }
    fn push(
        &self,
        _: PathBuf,
        _: String,
        _: String,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn create(&self, _: PathBuf, _: PrDraft) -> BoxFuture<'_, Result<PrInfo>> {
        self.later()
    }
    fn find(&self, _: PathBuf, _: String, _: String) -> BoxFuture<'_, Result<Option<PrInfo>>> {
        self.later()
    }
    fn view(&self, _: PathBuf, _: String, _: u64) -> BoxFuture<'_, Result<PrStatus>> {
        self.later()
    }
    fn failed_log(&self, _: PathBuf, _: String, _: u64) -> BoxFuture<'_, Result<String>> {
        self.later()
    }
    fn issues(
        &self,
        _: PathBuf,
        _: String,
        _: Option<String>,
    ) -> BoxFuture<'_, Result<Vec<IssueSummary>>> {
        self.later()
    }
    fn my_pulls(&self, _: PathBuf, _: String) -> BoxFuture<'_, Result<Vec<MyPull>>> {
        self.later()
    }
    fn issue(&self, _: PathBuf, _: String, _: u64) -> BoxFuture<'_, Result<Issue>> {
        self.later()
    }
    fn clone_repo(
        &self,
        _: CloneId,
        _: String,
        _: PathBuf,
        _: EventSink,
        _: CloneCancel,
    ) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
}

impl Secrets for Unavailable {
    fn status(&self) -> SecretStoreStatus {
        SecretStoreStatus::Unavailable {
            reason: format!("{} is not available in this build", self.0),
        }
    }
    fn list(&self, _: &ProjectId) -> Result<Vec<SecretInfo>> {
        Ok(Vec::new())
    }
    fn set(&self, _: &ProjectId, _: SecretInfo, _: SecretValue) -> Result<()> {
        self.err()
    }
    fn remove(&self, _: &ProjectId, _: &str) -> Result<()> {
        self.err()
    }
    fn remove_project(&self, _: &ProjectId) -> Result<()> {
        Ok(())
    }
    fn value(&self, _: &ProjectId, _: &str) -> Result<SecretValue> {
        self.err()
    }
}

impl IdeTools for Unavailable {
    fn handle(
        &self,
        _: crate::Core,
        _: ToolCaller,
        message: serde_json::Value,
    ) -> BoxFuture<'_, Option<serde_json::Value>> {
        Box::pin(async move {
            let id = message.get("id")?.clone();
            Some(serde_json::json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": {"code": -32601, "message": format!("{} is not available in this build", self.0)},
            }))
        })
    }
}

impl LanguageServers for Unavailable {
    fn known(&self, _: Vec<ExtServer>) -> BoxFuture<'_, Vec<KnownServer>> {
        Box::pin(async { Vec::new() })
    }
    fn sandbox(&self) -> Option<String> {
        None
    }
    fn start(&self, _: ServerSpec, _: ServerHost) -> BoxFuture<'_, Result<StartedServer>> {
        Box::pin(async move { self.err() })
    }
    fn run_tool(&self, _: ToolRun) -> BoxFuture<'_, Result<ToolOutput>> {
        Box::pin(async move { self.err() })
    }
}

impl DevServers for Unavailable {
    fn status(&self) -> SandboxStatus {
        SandboxStatus::Unavailable {
            reason: format!("{} is not available in this build", self.0),
        }
    }
    fn start(&self, _: &PodSpec, _: DevServerSpec, _: Arc<dyn ServerSink>) -> Result<()> {
        self.err()
    }
    fn stop(&self, _: &ServerId, _: Duration) {}
    fn connect(&self, _: PathBuf, _: u16) -> BoxFuture<'_, Result<PodConn>> {
        self.later()
    }
    fn setup(
        &self,
        _: &PodSpec,
        _: Vec<SetupStep>,
        _: Arc<dyn SetupSink>,
    ) -> BoxFuture<'_, Result<SetupEnd>> {
        self.later()
    }

    fn pod_ended(&self, _: PathBuf) -> BoxFuture<'_, ()> {
        Box::pin(async {})
    }
}

impl Browser for Unavailable {
    fn status(&self) -> SandboxStatus {
        DevServers::status(self)
    }
    fn refusal(&self) -> Option<BrowserRefusal> {
        Some(BrowserRefusal::NotSupported)
    }
    fn open(
        &self,
        _: SessionId,
        _: SandboxProfile,
        _: String,
        _: Option<(u32, u32)>,
        _: Arc<dyn BrowserSink>,
    ) -> BoxFuture<'_, Result<PageInfo>> {
        self.later()
    }
    fn close(&self, _: &PageId) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn end(&self, _: &SessionId) {}
    fn screencast(&self, _: &PageId, _: bool) -> Result<()> {
        self.err()
    }
    fn input(&self, _: &PageId, _: InputEvent) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn snapshot(
        &self,
        _: &PageId,
        _: Option<String>,
        _: Option<u32>,
    ) -> BoxFuture<'_, Result<String>> {
        self.later()
    }
    fn act(&self, _: &PageId, _: PageAction) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn console(&self, _: &PageId, _: u64, _: usize) -> Result<Vec<ConsoleEntry>> {
        self.err()
    }
    fn network(&self, _: &PageId, _: u64, _: usize) -> Result<Vec<NetworkEntry>> {
        self.err()
    }
    fn screenshot(&self, _: &PageId, _: Option<String>, _: bool) -> BoxFuture<'_, Result<Vec<u8>>> {
        self.later()
    }
    fn pick_at(&self, _: &PageId, _: i32, _: i32, _: u32) -> BoxFuture<'_, Result<Pick>> {
        self.later()
    }
    fn inspect(&self, _: &PageId, _: ElementRef) -> BoxFuture<'_, Result<Inspected>> {
        self.later()
    }
}
