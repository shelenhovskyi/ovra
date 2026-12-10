//! Device simulators.

use super::*;
use crate::protocol::secrets::SecretValue;
use crate::protocol::simulator::{
    DeviceId, SavedAppData, SimCrash, SimFound, SimFrame, SimInput, SimLogLine, SimLogQuery,
    SimLogs, SimProfile, SimProfileQuery, SimScreen, SimSetting, SimTree,
};
use crate::protocol::{ErrorCode, ProtocolError};
use std::fmt::Debug;
use std::path::Path;

/// The iOS Simulator for the side panel (implemented by `ovra-simulator`
/// with the person's `xcrun` and AXe; ADR 0023): the person's Simulator tab
/// and, through `Core::simulator_*`, workers' `simulator_*` tools.
pub trait Simulators: Send + Sync + Debug {
    /// What this computer has. A computer without Xcode answers
    /// `available: false`, not an error.
    fn find(&self) -> BoxFuture<'_, Result<SimFound>>;
    /// Starts the simulator without a window; one already running is fine.
    fn boot<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>>;
    /// Shuts the simulator down; one not running is fine.
    fn shutdown<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>>;
    /// What the simulator's own data takes on disk; `None` where unknown.
    fn data_bytes<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<Option<u64>>> {
        let _ = device;
        Box::pin(async { Ok(None) })
    }
    /// Erases the simulator, which must not run: apps, data and sign-ins
    /// go, as on a new one.
    fn erase<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        let _ = device;
        Box::pin(async {
            Err(ProtocolError::new(
                ErrorCode::Unavailable,
                "simulators cannot be erased here",
            ))
        })
    }
    /// The running simulator's screen as a PNG.
    fn screen<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>>;
    /// The Simulator tab's next frame (`simulator.frame`): one newer than
    /// `after` from a stream kept while frames are asked for, or, where
    /// there is none, a screenshot with `seq` 0.
    fn frame<'a>(&'a self, device: &'a DeviceId, after: u64) -> BoxFuture<'a, Result<SimFrame>> {
        let _ = after;
        Box::pin(async move { self.screen(device).await.map(SimFrame::from) })
    }
    /// Shows the running simulator in Xcode's Simulator window.
    fn window<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>>;
    /// A checked [`SimInput`] (`SimInput::check`); fails when AXe is missing.
    fn input<'a>(&'a self, device: &'a DeviceId, input: &'a SimInput) -> BoxFuture<'a, Result<()>>;
    /// Installs AXe with the person's Homebrew and checks that it starts;
    /// fails without Homebrew, saying why.
    fn install_axe(&self) -> BoxFuture<'_, Result<()>>;
    /// Installs the app bundle `app` (a `.app` folder, relative to `root`)
    /// on the running simulator: only when, right then, it lies inside
    /// `root` with no symbolic link on the way, so a link swapped in after
    /// the core's check cannot point it at another app of the computer.
    fn install<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
        app: &'a Path,
    ) -> BoxFuture<'a, Result<()>>;
    /// Starts the installed app with bundle id `bundle`, ending a running
    /// copy first.
    fn launch<'a>(&'a self, device: &'a DeviceId, bundle: &'a str) -> BoxFuture<'a, Result<()>>;
    /// Taps `(x, y)` (ten-thousandths of the screen) and types `value`
    /// there, only while the element at that point is a password (secure
    /// text) field: anything else is refused and nothing is typed. `value`
    /// goes on no command line and into no error.
    fn type_password<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
        value: &'a SecretValue,
    ) -> BoxFuture<'a, Result<()>>;
    /// Log lines of the running simulator's apps, as `query` asks, oldest
    /// first, with how many earlier ones were left out. The core applies
    /// `grep` and its own limits again.
    fn logs<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimLogQuery,
    ) -> BoxFuture<'a, Result<SimLogs>>;
    /// Crash reports of apps on `device` (not of the system's processes)
    /// written in the last `seconds`, newest first.
    fn crashes<'a>(
        &'a self,
        device: &'a DeviceId,
        seconds: u32,
    ) -> BoxFuture<'a, Result<Vec<SimCrash>>>;
    /// The running simulator's accessibility tree.
    fn tree<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimTree>>;
    /// The label of the element at `at` (ten-thousandths of the screen) on
    /// the running simulator; empty where it has none.
    fn label_at<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
    ) -> BoxFuture<'a, Result<String>>;
    /// Copies the data container of the installed app `bundle` (a checked
    /// bundle id) on `device` into a new folder under `root`, a folder of
    /// Ovra's own: as clones where the disk can, so it costs little room.
    /// Keeps the newest few copies per app and device. Fails, copying
    /// nothing, when the app has no data container.
    fn save_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        root: &'a Path,
        before_restore: bool,
    ) -> BoxFuture<'a, Result<SavedAppData>>;
    /// The copies under `root` of `device`'s apps' data, newest first.
    fn saved_data<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SavedAppData>>>;
    /// Ends the app `bundle` and puts its copy `id` under `root` in place
    /// of its data container's contents.
    fn restore_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        root: &'a Path,
        id: &'a str,
    ) -> BoxFuture<'a, Result<()>>;
    /// A checked [`SimSetting`] (`SimSetting::check`) on the running simulator.
    fn set<'a>(
        &'a self,
        device: &'a DeviceId,
        setting: &'a SimSetting,
    ) -> BoxFuture<'a, Result<()>>;
    /// Records the running app of a checked [`SimProfileQuery`] with
    /// Instruments and reads the recording back; the recording itself is
    /// not kept.
    fn profile<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimProfileQuery,
    ) -> BoxFuture<'a, Result<SimProfile>>;
    /// Log lines of the running simulator's installed apps as they are
    /// written, until the receiver is dropped or the simulator stops.
    fn follow<'a>(
        &'a self,
        device: &'a DeviceId,
    ) -> BoxFuture<'a, Result<tokio::sync::mpsc::Receiver<SimLogLine>>>;
}

impl Simulators for Unavailable {
    fn find(&self) -> BoxFuture<'_, Result<SimFound>> {
        Box::pin(async { Ok(SimFound::default()) })
    }
    fn boot<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn shutdown<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn screen<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>> {
        self.later()
    }
    fn window<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn input<'a>(&'a self, _: &'a DeviceId, _: &'a SimInput) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn install_axe(&self) -> BoxFuture<'_, Result<()>> {
        self.later()
    }
    fn install<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a Path,
        _: &'a Path,
    ) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn launch<'a>(&'a self, _: &'a DeviceId, _: &'a str) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn type_password<'a>(
        &'a self,
        _: &'a DeviceId,
        _: (u16, u16),
        _: &'a SecretValue,
    ) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn logs<'a>(&'a self, _: &'a DeviceId, _: &'a SimLogQuery) -> BoxFuture<'a, Result<SimLogs>> {
        self.later()
    }
    fn crashes<'a>(&'a self, _: &'a DeviceId, _: u32) -> BoxFuture<'a, Result<Vec<SimCrash>>> {
        self.later()
    }
    fn tree<'a>(&'a self, _: &'a DeviceId) -> BoxFuture<'a, Result<SimTree>> {
        self.later()
    }
    fn label_at<'a>(&'a self, _: &'a DeviceId, _: (u16, u16)) -> BoxFuture<'a, Result<String>> {
        self.later()
    }
    fn save_data<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a str,
        _: &'a Path,
        _: bool,
    ) -> BoxFuture<'a, Result<SavedAppData>> {
        self.later()
    }
    fn saved_data<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SavedAppData>>> {
        self.later()
    }
    fn restore_data<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a str,
        _: &'a Path,
        _: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn set<'a>(&'a self, _: &'a DeviceId, _: &'a SimSetting) -> BoxFuture<'a, Result<()>> {
        self.later()
    }
    fn profile<'a>(
        &'a self,
        _: &'a DeviceId,
        _: &'a SimProfileQuery,
    ) -> BoxFuture<'a, Result<SimProfile>> {
        self.later()
    }
    fn follow<'a>(
        &'a self,
        _: &'a DeviceId,
    ) -> BoxFuture<'a, Result<tokio::sync::mpsc::Receiver<SimLogLine>>> {
        self.later()
    }
}
