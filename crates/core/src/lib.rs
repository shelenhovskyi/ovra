//! Ovra core: the protocol spoken between the UI and the core, and the core itself.
//!
//! This crate must stay free of UI and OS dependencies (see ADR 0002). Every
//! front end (Tauri window, headless daemon, tests) drives the same [`Core`].
//! Work that touches the OS (files, the project database, other apps) is done
//! by services behind the traits in [`services`]; front ends plug in real
//! implementations from other crates, tests plug in the fakes from [`fakes`].

mod agents;
mod apps;
mod audit;
mod backup;
mod browser;
mod catalog;
pub use ovra_services::child_path;
mod cloning;
mod code;
mod companion;
mod computer;
mod context;
mod core;
pub mod crash;
mod db;
mod desktop;
mod destructive;
pub mod ext;
#[cfg(any(test, feature = "fakes"))]
pub mod fakes;
#[cfg(feature = "fuzzing")]
pub mod fuzzing;
mod git;
mod grammars;
mod groups;
mod guide;
mod logs;
mod lsp;
mod net;
pub mod netproxy;
pub use ovra_services::no_prompts;
mod orchestration;
pub use ovra_services::path;
mod places;
pub use ovra_services::plugin_parts;
mod policy;
mod tunnels;
pub use policy::decide_in_hook;
mod ondevice;
mod power;
mod pr;
pub use ovra_protocol as protocol;
pub use ovra_services::protected;
#[cfg(any(test, feature = "fakes"))]
pub use ovra_services::test_path;
pub mod provenance;
mod remote;
mod resources;
pub mod runtimes;
mod schedules;
mod search;
mod secrets;
mod servers;
pub mod services;
mod setup;
mod shell;
mod simulator;
pub mod ssh;
mod stats;
mod team;
pub mod untrusted;
mod update;

pub use crate::code::{MAX_FILTER, callable_from_code, filter_script};
pub use crate::companion::desktop_only;
pub use crate::context::names_secret;
pub use crate::core::{Client, Core, CoreBuilder};
pub use crate::orchestration::{
    CopiesCleaned, MergeArgs, MergeDone, OUTPUT_CHARS, OtherTask, OtherTasks, Output, OutputQuery,
    Pick, PushArgs, Pushed, ReplyDone, ReviewGit, Settle, Started, WorkerState, ovra_decides,
};
pub use crate::simulator::look::{AgentElement, AgentTree, Finding};
pub use crate::simulator::{AgentInput, AgentSimulators, SimOwner};
