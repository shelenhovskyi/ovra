//! Language servers.

use super::*;
use crate::protocol::lsp::KnownServer;
use crate::protocol::projects::ProjectId;
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;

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
