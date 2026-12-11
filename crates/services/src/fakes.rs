//! In-memory fakes of every service, for tests in this and other crates
//! (enable the `fakes` feature in `[dev-dependencies]`).

use crate::protocol::{ErrorCode, ProtocolError};
use std::sync::{Mutex, MutexGuard, PoisonError};

mod apps;
mod attachments;
mod browser;
mod db;
mod desktop;
mod ext;
mod forge;
mod git;
mod ondevice;
mod pinned;
mod power;
mod servers;
mod simulator;
mod ssh;
mod tunnels;
mod updates;
pub mod wait;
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
pub use db::FakeDatabases;
pub use desktop::FakeDesktopApps;
pub use ext::FakeExtensions;
pub use forge::MemoryForge;
pub use git::MemoryGit;
pub use ondevice::FakeOnDevice;
pub use pinned::FakePinnedFiles;
pub use power::{FakeBackups, FakeCrashReports, FakeKeepAwake, FakePowerSource, FakePresence};
pub use servers::{FakeDevServer, FakeDevServers};
pub use simulator::{FAKE_SCREEN, FakeSimulators, Typed};
pub use ssh::MemoryRemoteHosts;
pub use tunnels::FakeTunnels;
pub use updates::FakeUpdates;
pub use worktrees::MemoryWorktrees;

mod fs;
mod netproxy;
mod projects;
mod resources;
mod sandbox;
mod store;
mod terminals;

pub use fs::*;
pub use netproxy::*;
pub use projects::*;
pub use resources::*;
pub use sandbox::*;
pub use store::*;
pub use terminals::*;

#[doc(hidden)]
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[doc(hidden)]
pub fn not_found(what: impl std::fmt::Display) -> ProtocolError {
    ProtocolError::new(ErrorCode::NotFound, format!("{what} not found"))
}
