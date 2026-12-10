//! In-memory fakes of every service, for tests in this and other crates
//! (enable the `fakes` feature in `[dev-dependencies]`).

use crate::protocol::{ErrorCode, ProtocolError};
use std::sync::{Mutex, MutexGuard, PoisonError};

mod apps;
mod attachments;
mod browser;
mod code;
mod db;
mod desktop;
mod ext;
mod forge;
mod git;
mod lsp;
mod ondevice;
mod pinned;
mod power;
mod remote;
mod servers;
mod simulator;
mod ssh;
mod tools;
mod tunnels;
mod updates;
mod worktrees;

/// An absolute path for tests on every OS, as a `&'static str`: the Unix
/// path itself, or with a drive in front on Windows (`C:/work/a`), where
/// `/work/a` is not absolute. Compare built paths as `Path`s, not strings.
#[macro_export]
macro_rules! test_path {
    ($path:literal) => {
        if cfg!(windows) {
            concat!("C:", $path)
        } else {
            $path
        }
    };
}

pub use apps::FakeAppPages;
pub use attachments::MemoryAttachments;
pub use browser::{FAKE_PNG, FakeBrowser, FakePage};
pub use code::FakeCodeRunner;
pub use db::FakeDatabases;
pub use desktop::FakeDesktopApps;
pub use ext::FakeExtensions;
pub use forge::MemoryForge;
pub use git::MemoryGit;
pub use lsp::{FakeLanguageServers, FakeServer, HostRecord};
pub use ondevice::FakeOnDevice;
pub use pinned::FakePinnedFiles;
pub use power::{FakeBackups, FakeCrashReports, FakeKeepAwake, FakePowerSource};
pub use remote::FakeRemote;
pub use servers::{FakeDevServer, FakeDevServers};
pub use simulator::{FAKE_SCREEN, FakeSimulators, Typed};
pub use ssh::MemoryRemoteHosts;
#[cfg(test)]
pub(crate) use tools::before_hook;
pub use tools::tool;
pub use tunnels::FakeTunnels;
pub use updates::FakeUpdates;
pub use worktrees::MemoryWorktrees;

mod agent;
mod fs;
mod netproxy;
mod projects;
mod resources;
mod sandbox;
mod store;
mod terminals;

pub use agent::*;
pub use fs::*;
pub use netproxy::*;
pub use projects::*;
pub use resources::*;
pub use sandbox::*;
pub use store::*;
pub use terminals::*;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn not_found(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("{what} not found"))
}
