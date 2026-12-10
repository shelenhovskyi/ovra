//! `terminals.*`: shells in a pseudo-terminal, one per terminal tab.

use serde::{Deserialize, Serialize};

use super::agents::SessionId;
use super::projects::ProjectId;

/// Assigned by the terminal service when a terminal opens.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TerminalId(pub String);

/// Size in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TermSize {
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", content = "params")]
pub enum TerminalsRequest {
    /// Starts the user's shell in the project root, or in `cwd`: a
    /// project-relative folder inside the project (not a symlink), or in
    /// the work dir of the task `session` (its copy, or the project's
    /// folder), where its `!` commands run; `session` wins over `cwd`.
    /// With `run` (a program and its arguments, no shell) it runs that
    /// instead of the shell, as the person's own, and ends when it does
    /// (`docs/specs/editor-tests.md`).
    #[serde(rename = "terminals.open")]
    Open {
        project: ProjectId,
        size: TermSize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cwd: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<SessionId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run: Option<Vec<String>>,
    },
    /// Types into the terminal. Answers `ok`.
    #[serde(rename = "terminals.input")]
    Input { id: TerminalId, data: String },
    /// Answers `ok`.
    #[serde(rename = "terminals.resize")]
    Resize { id: TerminalId, size: TermSize },
    /// Ends the shell. Answers `ok`; `terminals.exited` follows.
    #[serde(rename = "terminals.close")]
    Close { id: TerminalId },
    /// The kept tail of the terminal's output, for a front end that missed
    /// events (`info.resync`, a reconnect or a gap in `seq`). An ended
    /// terminal answers until it is closed.
    #[serde(rename = "terminals.scrollback")]
    Scrollback { id: TerminalId },
    /// The commands that run in terminals now, besides their shells.
    /// `terminals.command` tells of each change after it.
    #[serde(rename = "terminals.commands")]
    Commands,
    /// The terminals agents opened (`term_open`) and still have.
    /// `terminals.agents` tells of each change after it.
    #[serde(rename = "terminals.agents")]
    Agents,
    /// The person takes an agent's terminal over (`taken`), or gives it
    /// back: while taken, the agent's keys are refused. Answers `ok`.
    #[serde(rename = "terminals.take")]
    Take { id: TerminalId, taken: bool },
}

/// A terminal an agent opened for an interactive command (a REPL, a
/// full-screen program) and drives with keys. The person can watch it and
/// take it over.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentTerminal {
    pub id: TerminalId,
    pub session: SessionId,
    pub project: ProjectId,
    /// What it is for, in the agent's few words.
    pub description: String,
    /// The command it runs, as the agent gave it.
    pub command: String,
    /// The person took it over: the agent's keys are refused.
    pub taken: bool,
}

/// A command a terminal's shell runs in the foreground: what was typed
/// and is still running, like `just e2e`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandNow {
    /// Its command line, cut to a few hundred characters.
    pub line: String,
    /// When the terminal was first seen running it, ms since the Unix epoch.
    pub since_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TerminalCommand {
    pub id: TerminalId,
    #[serde(flatten)]
    pub now: CommandNow,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum TerminalsResponse {
    #[serde(rename = "terminals.opened")]
    Opened { id: TerminalId },
    /// `data` is the last output (about 1 MiB, whole characters) up to and
    /// including the output event numbered `seq`; 0 before any output.
    #[serde(rename = "terminals.scrollback")]
    Scrollback { data: String, seq: u64 },
    #[serde(rename = "terminals.commands")]
    Commands { commands: Vec<TerminalCommand> },
    #[serde(rename = "terminals.agents")]
    Agents { terminals: Vec<AgentTerminal> },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum TerminalsEvent {
    /// Output as UTF-8 text. The service holds back a multi-byte character
    /// split across reads until it is complete. `seq` counts the output
    /// events of one terminal from 1, so a front end can spot a gap.
    #[serde(rename = "terminals.output")]
    Output {
        id: TerminalId,
        data: String,
        seq: u64,
    },
    /// The shell ended. `code` is missing when it was killed by a signal.
    #[serde(rename = "terminals.exited")]
    Exited { id: TerminalId, code: Option<i32> },
    /// The terminal's shell started running `command` in the foreground,
    /// or (`None`) is back at its prompt. Some systems never tell (Windows).
    #[serde(rename = "terminals.command")]
    Command {
        id: TerminalId,
        command: Option<CommandNow>,
    },
    /// Agents' terminals changed: all of them now.
    #[serde(rename = "terminals.agents")]
    Agents { terminals: Vec<AgentTerminal> },
}
