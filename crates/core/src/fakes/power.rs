use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{KeepAwake, PowerSource, Result};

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

/// Backups kept in memory: each copy is made at [`FakeBackups::now`].
#[derive(Debug, Default)]
pub struct FakeBackups {
    /// The time the next copy is made at (milliseconds since the epoch).
    pub now: std::sync::atomic::AtomicU64,
    /// When each copy was made, oldest first.
    pub made: Mutex<Vec<u64>>,
}

impl crate::services::Backups for FakeBackups {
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
}
