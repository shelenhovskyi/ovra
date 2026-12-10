//! Dev servers in sandbox pods, one pod per work dir
//! (`docs/specs/servers-and-browser.md`, ADR 0008).
//! Contract: `ovra_core::services::DevServers`.
//!
//! A pod is this program itself in pod mode ([`pod_init_if_asked`]),
//! started through the `Sandbox` with the pod's profile. Ovra drives it
//! over `<pod dir>/control.sock` (`control`); each server port is reached
//! through `<pod dir>/<port>.sock`, never through a host port. A work
//! dir's setup steps (`docs/specs/worktree-setup.md`) run in the same pod,
//! one after another, without a port. Without a sandbox nothing runs,
//! except what the core asks to run without one (`PodSpec::unsandboxed`):
//! on a Mac in a pod as above, on Windows (no sandbox for servers, no Unix
//! sockets) as plain processes on the loopback (`direct`).

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ovra_core::protocol::servers::ServerId;
use ovra_core::services::{
    BoxFuture, DevServerSpec, DevServers, PodConn, PodSpec, Result, Sandbox, SandboxStatus,
    ServerSink, SetupEnd, SetupSink, SetupStep,
};

#[cfg(target_os = "linux")]
mod confine;
mod containers;
#[cfg(unix)]
mod control;
#[cfg(any(not(unix), test))]
mod direct;
#[cfg(unix)]
mod init;
mod pages;
#[cfg(unix)]
mod pods;
mod ready;
mod screens;
#[cfg(unix)]
mod sockets;

pub use containers::DockerContainers;
pub use pages::StaticPages;
pub use screens::ScreenPages;

/// If this process was started as a server pod, runs it and never
/// returns. Otherwise returns at once. Call it first in `main`, before any
/// threads start, like `ovra_sandbox::helper_if_asked`.
pub fn pod_init_if_asked() {
    #[cfg(unix)]
    init::pod_init_if_asked();
}

/// The longest socket path a pod may have: Unix socket paths end at about
/// 100 bytes (108 on Linux, 104 on macOS, with the final zero).
const MAX_SOCKET_PATH: usize = 99;

/// The longest name of a pod's folder and a socket in it: `/<16 hex>/control.sock`.
const POD_SOCKET_TAIL: usize = 1 + 16 + 1 + "control.sock".len();

/// Makes a new folder only this user can open, for the pods' folders, in a
/// place servers never need to write: `$XDG_RUNTIME_DIR` when it is in
/// `/run` and short enough, else `/var/tmp`. The Linux sandbox hides both
/// (`/run` and `/var/tmp` are empty there). Not the temporary folder:
/// servers could then make nothing right in it, since they may not make
/// entries in any folder above their pod's (`confine`). Fails, naming the
/// limit, if a pod's socket path there would not fit.
pub fn servers_dir() -> std::io::Result<PathBuf> {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute() && dir.starts_with("/run") && dir.is_dir());
    let name = format!("ovra-srv-{:016x}", rand::random::<u64>());
    let dir = runtime
        .map(|base| base.join(&name))
        .filter(|dir| socket_paths_fit(dir))
        .unwrap_or_else(|| fallback().join(&name));
    if cfg!(unix) && !socket_paths_fit(&dir) {
        return Err(too_long(&dir));
    }
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    Ok(dir)
}

/// Where pods' folders go without a runtime folder. Pods run only on
/// Unix; elsewhere the folder stays empty, but Ovra still starts.
fn fallback() -> PathBuf {
    if cfg!(unix) {
        PathBuf::from("/var/tmp")
    } else {
        std::env::temp_dir()
    }
}

/// Whether every socket of a pod in `dir` has a path short enough.
fn socket_paths_fit(dir: &Path) -> bool {
    dir.as_os_str().len() + POD_SOCKET_TAIL <= MAX_SOCKET_PATH
}

fn too_long(dir: &Path) -> std::io::Error {
    std::io::Error::other(format!(
        "{} is too long for the pods' sockets: their paths must stay under {} bytes",
        dir.display(),
        MAX_SOCKET_PATH + 1
    ))
}

/// The real dev servers.
#[derive(Debug)]
pub struct PodServers {
    #[cfg(unix)]
    pods: pods::Pods,
    #[cfg(not(unix))]
    direct: direct::Direct,
    pages: StaticPages,
}

impl PodServers {
    /// Servers in pods made by `sandbox`, with each pod's folder in `dir`
    /// (keep it short: Unix socket paths are limited to about 100 bytes).
    pub fn new(sandbox: Arc<dyn Sandbox>, dir: PathBuf) -> Self {
        #[cfg(not(unix))]
        let _ = (sandbox, dir);
        Self {
            #[cfg(unix)]
            pods: pods::Pods::new(sandbox, dir),
            #[cfg(not(unix))]
            direct: direct::Direct::default(),
            pages: StaticPages::default(),
        }
    }

    /// The program that calls [`pod_init_if_asked`] first thing; by
    /// default this process's own executable.
    #[cfg_attr(not(unix), allow(unused_mut))]
    pub fn program(mut self, program: PathBuf) -> Self {
        #[cfg(unix)]
        {
            self.pods.program = program;
        }
        #[cfg(not(unix))]
        let _ = program;
        self
    }
}

#[cfg(unix)]
impl DevServers for PodServers {
    fn status(&self) -> SandboxStatus {
        self.pods.status()
    }

    fn start(&self, pod: &PodSpec, server: DevServerSpec, sink: Arc<dyn ServerSink>) -> Result<()> {
        self.pods.start(pod, server, sink)
    }

    fn stop(&self, id: &ServerId, grace: Duration) {
        self.pods.stop(id, grace);
    }

    fn connect(&self, work_dir: PathBuf, port: u16) -> BoxFuture<'_, Result<PodConn>> {
        Box::pin(self.pods.connect(work_dir, port))
    }

    fn setup(
        &self,
        pod: &PodSpec,
        steps: Vec<SetupStep>,
        sink: Arc<dyn SetupSink>,
    ) -> BoxFuture<'_, Result<SetupEnd>> {
        Box::pin(self.pods.setup(pod.clone(), steps, sink))
    }

    fn pod_ended(&self, work_dir: PathBuf) -> BoxFuture<'_, ()> {
        Box::pin(self.pods.ended(work_dir))
    }

    fn pod_pid(&self, work_dir: &Path) -> Option<u32> {
        self.pods.pid(work_dir)
    }

    fn runs_unsandboxed(&self) -> bool {
        pods::UNSANDBOXED
    }

    fn pages(&self, root: PathBuf, open_web: bool) -> BoxFuture<'_, Result<String>> {
        Box::pin(self.pages.serve(root, open_web))
    }
}

#[cfg(not(unix))]
impl DevServers for PodServers {
    fn status(&self) -> SandboxStatus {
        SandboxStatus::Unavailable {
            reason: "this system has no sandbox for servers yet".into(),
        }
    }

    fn start(&self, pod: &PodSpec, server: DevServerSpec, sink: Arc<dyn ServerSink>) -> Result<()> {
        self.direct.start(pod, server, sink)
    }

    fn stop(&self, id: &ServerId, grace: Duration) {
        self.direct.stop(id, grace);
    }

    fn connect(&self, work_dir: PathBuf, port: u16) -> BoxFuture<'_, Result<PodConn>> {
        Box::pin(self.direct.connect(work_dir, port))
    }

    fn setup(
        &self,
        pod: &PodSpec,
        steps: Vec<SetupStep>,
        sink: Arc<dyn SetupSink>,
    ) -> BoxFuture<'_, Result<SetupEnd>> {
        Box::pin(self.direct.setup(pod.clone(), steps, sink))
    }

    fn pod_ended(&self, work_dir: PathBuf) -> BoxFuture<'_, ()> {
        Box::pin(self.direct.ended(work_dir))
    }

    fn runs_unsandboxed(&self) -> bool {
        true
    }

    fn pages(&self, root: PathBuf, open_web: bool) -> BoxFuture<'_, Result<String>> {
        Box::pin(self.pages.serve(root, open_web))
    }
}
