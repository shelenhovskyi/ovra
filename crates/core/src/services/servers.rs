//! Dev servers in sandbox pods and worktree setup.

use super::*;
use crate::protocol::projects::ProjectId;
use crate::protocol::servers::{ServerId, ServerReady, ServerStatus};
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};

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
