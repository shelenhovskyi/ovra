//! Code mode and the IDE tools agents call.

use super::*;
use crate::protocol::agents::SessionId;
use crate::protocol::projects::ProjectId;
use std::fmt::Debug;
use std::time::Duration;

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
