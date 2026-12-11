use std::collections::BTreeMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::protocol::{ErrorCode, ProtocolError};
use crate::{ImportedData, KeepAwake, PowerSource, Presence, Result};

use super::lock;

/// Records each change of the hold; with `failing`, refuses to hold.
#[derive(Debug, Default)]
pub struct FakeKeepAwake {
    /// Every state it was asked for that differed from the last one.
    pub changes: Mutex<Vec<bool>>,
    awake: Mutex<bool>,
    failing: bool,
}

impl FakeKeepAwake {
    /// One whose system cannot keep the computer awake.
    pub fn failing() -> Self {
        Self {
            failing: true,
            ..Self::default()
        }
    }

    pub fn awake(&self) -> bool {
        *lock(&self.awake)
    }
}

impl KeepAwake for FakeKeepAwake {
    fn set_awake(&self, awake: bool) -> Result<()> {
        if awake && self.failing {
            return Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "this system cannot keep the computer awake",
            ));
        }
        let mut now = lock(&self.awake);
        if *now != awake {
            *now = awake;
            lock(&self.changes).push(awake);
        }
        Ok(())
    }
}

/// A power source the test switches with [`FakePowerSource::set`]; on
/// mains power at first.
#[derive(Debug, Default)]
pub struct FakePowerSource {
    battery: AtomicBool,
    /// How many times it was read.
    pub reads: AtomicUsize,
}

impl FakePowerSource {
    /// Runs on battery (`true`) or mains power from now on.
    pub fn set(&self, on_battery: bool) {
        self.battery.store(on_battery, Ordering::SeqCst);
    }
}

impl PowerSource for FakePowerSource {
    fn on_battery(&self) -> bool {
        self.reads.fetch_add(1, Ordering::SeqCst);
        self.battery.load(Ordering::SeqCst)
    }
}

/// A person the test sends away or brings back with
/// [`FakePresence::set`]; unknown (`None`) at first.
#[derive(Debug, Default)]
pub struct FakePresence {
    idle: Mutex<Option<std::time::Duration>>,
}

impl FakePresence {
    /// Idle this long from now on; `None`: the system cannot tell.
    pub fn set(&self, idle: Option<std::time::Duration>) {
        *lock(&self.idle) = idle;
    }
}

impl Presence for FakePresence {
    fn idle_for(&self) -> Option<std::time::Duration> {
        *lock(&self.idle)
    }
}

/// Backups kept in memory: each copy is made at [`FakeBackups::now`].
/// An import answers [`FakeBackups::merged`].
#[derive(Debug, Default)]
pub struct FakeBackups {
    /// The time the next copy is made at (milliseconds since the epoch).
    pub now: std::sync::atomic::AtomicU64,
    /// When each copy was made, oldest first.
    pub made: Mutex<Vec<u64>>,
    /// Each export's UI preferences, in order; the n-th is `e<n>.ovra`.
    pub exports: Mutex<Vec<BTreeMap<String, String>>>,
    /// Each kept import file, in order; the n-th is `i<n>.ovra`.
    pub received: Mutex<Vec<Vec<u8>>>,
    /// Each import's name and how many copies had been made by then.
    pub imported: Mutex<Vec<(String, usize)>>,
    /// What an import brings in.
    pub merged: Mutex<ImportedData>,
}

impl crate::Backups for FakeBackups {
    fn last_backup_ms(&self) -> Result<Option<u64>> {
        Ok(lock(&self.made).last().copied())
    }

    fn back_up(&self) -> Result<u64> {
        let at = self.now.load(Ordering::SeqCst);
        let mut made = lock(&self.made);
        made.push(at);
        let extra = made.len().saturating_sub(7);
        made.drain(..extra);
        Ok(at)
    }

    fn export(&self, ui: &BTreeMap<String, String>, _: &str) -> Result<String> {
        let mut exports = lock(&self.exports);
        exports.push(ui.clone());
        Ok(format!("e{}.ovra", exports.len()))
    }

    fn receive(&self, bytes: &[u8]) -> Result<String> {
        let mut received = lock(&self.received);
        received.push(bytes.to_vec());
        Ok(format!("i{}.ovra", received.len()))
    }

    fn import(&self, name: &str) -> Result<ImportedData> {
        let made = lock(&self.made).len();
        lock(&self.imported).push((name.to_owned(), made));
        Ok(lock(&self.merged).clone())
    }
}

/// Crash reports kept in memory: what [`FakeCrashReports::last`] holds
/// is the last run's report; each added entry is kept in order.
#[derive(Debug, Default)]
pub struct FakeCrashReports {
    pub last: Mutex<Option<crate::protocol::info::CrashReport>>,
    pub safe_start: bool,
    pub added: Mutex<Vec<String>>,
}

impl crate::CrashReports for FakeCrashReports {
    fn last(&self) -> Option<crate::protocol::info::CrashReport> {
        lock(&self.last).clone()
    }

    fn safe_start(&self) -> bool {
        self.safe_start
    }

    fn add(&self, entry: &str) {
        lock(&self.added).push(entry.to_owned());
    }
}
