//! Seams between the core and the outside world. Most live in
//! `ovra-services` (ADR 0043) and are re-exported here; the ones that name
//! the core's own types stay: agent runtimes, code mode, language servers
//! and the phone companion. Each has a fake in [`crate::fakes`].

pub use ovra_services::*;

pub use crate::agents::{AgentHost, BeforeTool, ToolRequest};
pub use crate::lsp::ServerHost;

mod agents;
mod code;
mod lsp;
mod remote;

pub use agents::*;
pub use code::*;
pub use lsp::*;
pub use remote::*;
