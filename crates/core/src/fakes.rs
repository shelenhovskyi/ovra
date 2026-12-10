//! In-memory fakes of every service, for tests in this and other crates
//! (enable the `fakes` feature in `[dev-dependencies]`). Most are in
//! `ovra-services` and re-exported here; these fake the seams that name the
//! core's own types.

pub use ovra_services::fakes::*;

mod agent;
mod code;
mod lsp;
mod remote;
mod tools;

pub use agent::*;
pub use code::FakeCodeRunner;
pub use lsp::{FakeLanguageServers, FakeServer, HostRecord};
pub use remote::FakeRemote;
#[cfg(test)]
pub(crate) use tools::before_hook;
pub use tools::tool;
