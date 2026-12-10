//! Seams between the Ovra core and the outside world (ADR 0043). Each
//! trait has a real implementation in its own crate and a fake in
//! [`fakes`]; the core uses them through `ovra_core::services`, which
//! re-exports this crate. Also the small checks those seams share: paths,
//! protected names, secret file names, SSH values, extension manifests.

pub use ovra_protocol as protocol;

pub mod child_path;
pub mod ext;
#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
pub mod glob;
pub mod no_prompts;
pub mod path;
pub mod plugin_parts;
pub mod protected;
pub mod secret_names;
pub mod ssh;

use crate::protocol::agents::Activity;
use crate::protocol::{ErrorCode, Event, ProtocolError};
use std::fmt::Debug;
use std::future::Future;
use std::pin::Pin;
use tokio::sync::broadcast;

mod agent_spec;
mod apps;
mod browser;
mod db;
mod extensions;
mod forge;
mod fs;
mod git;
mod machine;
mod netproxy;
mod remote;
mod sandbox;
mod servers;
mod simulator;
mod store;
mod terminal;
mod worktree;

pub use agent_spec::*;
pub use apps::*;
pub use browser::*;
pub use db::*;
pub use extensions::*;
pub use forge::*;
pub use fs::*;
pub use git::*;
pub use machine::*;
pub use netproxy::*;
pub use remote::*;
pub use sandbox::*;
pub use servers::*;
pub use simulator::*;
pub use store::*;
pub use terminal::*;
pub use worktree::*;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Told an answer so far, each time its text grows or the tool call it
/// runs changes (`AgentRuntime::answer_streaming`).
pub type Partial = Box<dyn Fn(Progress<'_>) + Send + Sync>;

/// An answer so far ([`Partial`]): the text of the message being written
/// and the tool call running now, if one is (an answer that acts reads,
/// searches and runs between its messages).
#[derive(Debug, Clone, Copy)]
pub struct Progress<'a> {
    pub text: &'a str,
    pub doing: Option<&'a Activity>,
}

/// An answer in a kept conversation (`AgentRuntime::converse`).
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
pub struct EventSink(broadcast::Sender<Event>);

impl EventSink {
    /// A sink over the core's event channel; only the core makes one.
    #[doc(hidden)]
    pub fn new(sender: broadcast::Sender<Event>) -> Self {
        Self(sender)
    }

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

/// Placeholder for services a front end has not wired in.
#[derive(Debug, Clone, Copy)]
pub struct Unavailable(pub &'static str);

impl Unavailable {
    pub fn err<T>(&self) -> Result<T> {
        Err(ProtocolError::new(
            ErrorCode::Unavailable,
            format!("{} is not available in this build", self.0),
        ))
    }
}

impl Unavailable {
    pub fn later<T: Send + 'static>(&self) -> BoxFuture<'static, Result<T>> {
        let result = self.err();
        Box::pin(async move { result })
    }
}
