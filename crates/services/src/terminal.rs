//! Terminals, long runs, containers and debuggers.

use super::*;
use crate::protocol::terminals::{TermSize, TerminalCommand, TerminalId};
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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

impl Containers for Unavailable {
    fn watch(&self, _: &Path, _: Arc<dyn ContainerSink>) -> Result<()> {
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
