//! Tool servers' screens (MCP Apps, ADR 0041).

use super::*;
use std::fmt::Debug;
use std::sync::Arc;

/// A tool server's screen as Ovra serves it (`docs/specs/mcp-apps.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenPage {
    /// The screen's HTML as the server gave it.
    pub html: String,
    /// The `Content-Security-Policy` header, without `frame-ancestors`,
    /// which the server of pages adds for the UI it serves.
    pub csp: String,
}

/// A project server's connection as its screens call it (ADR 0041),
/// held by the agent runtime for the session's life.
pub trait ScreenServer: Send + Sync + Debug {
    /// Whether a screen may call `tool`: its `_meta.ui.visibility` has
    /// `"app"`, and the person did not turn it off.
    fn screen_may_call(&self, tool: &str) -> bool;
    /// Sends `method` with `params` to the server and answers its result,
    /// or why there is none.
    fn call<'a>(
        &'a self,
        method: &'a str,
        params: serde_json::Value,
    ) -> BoxFuture<'a, std::result::Result<serde_json::Value, String>>;
}

/// A finished tool call whose tool has a screen, as the runtime reports
/// it (`docs/specs/mcp-apps.md`).
#[derive(Debug, Clone)]
pub struct ShownScreen {
    pub server: String,
    pub tool: String,
    pub tool_use_id: String,
    pub input: serde_json::Value,
    /// The server's `tools/call` result.
    pub result: serde_json::Value,
    /// The screen's HTML (`resources/read`, `text/html;profile=mcp-app`).
    pub html: String,
    /// The resource's `_meta.ui` (`csp`, ...), or null.
    pub meta: serde_json::Value,
    pub connection: Arc<dyn ScreenServer>,
}

/// Serves tool servers' screens on loopback (implemented in
/// `ovra-servers`; ADR 0041): one origin (its own listener) per `origin`
/// key, a path nobody can guess per page, nothing else. An origin keeps
/// only its newest 50 pages (a session's screen cap), so pages the core
/// forgot are not served for long.
pub trait AppPages: Send + Sync + Debug {
    /// Serves `page` from `origin`'s listener, starting it at its first
    /// page, and answers its URL (`http://localhost:<port>/<token>`).
    fn serve<'a>(&'a self, origin: &'a str, page: ScreenPage) -> BoxFuture<'a, Result<String>>;
    /// Stops `origin`'s listener and forgets its pages; an unknown key does
    /// nothing.
    fn close(&self, origin: &str);
}

impl AppPages for Unavailable {
    fn serve<'a>(&'a self, _: &'a str, _: ScreenPage) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn close(&self, _: &str) {}
}
