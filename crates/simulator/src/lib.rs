//! The iOS Simulator through the person's own tools (ADR 0023): Xcode's
//! `xcrun simctl` lists, boots and screenshots simulators, AXe (when
//! installed) taps, swipes and types. Both run as the person, without a
//! shell, with fixed arguments and a device id that is a UUID; Ovra never
//! installs either. Only macOS has them: elsewhere nothing is available.

mod args;
mod data;
mod fb;
mod hid;
mod look;
#[cfg(all(not(test), target_os = "macos"))]
mod mac;
mod parse;
mod profile;
mod reap;
mod serve;
mod stream;
mod touch;
mod warm;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use ovra_services::protocol::secrets::SecretValue;
use ovra_services::protocol::simulator::{
    DeviceId, SavedAppData, SimCrash, SimFound, SimFrame, SimInput, SimLogLine, SimLogQuery,
    SimLogs, SimProfile, SimProfileKind, SimProfileQuery, SimScreen, SimSetting, SimTree,
    TouchPhase,
};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use ovra_services::{BoxFuture, Result, Simulators};
use serve::Lane;
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;

/// The system's `ps`, at its fixed place.
pub(crate) const PS: &str = "/bin/ps";
/// Xcode's own launcher, at its fixed place.
const XCRUN: &str = "/usr/bin/xcrun";
/// Says which Xcode is in use.
const XCODE_SELECT: &str = "/usr/bin/xcode-select";
/// Opens applications on a Mac.
const OPEN: &str = "/usr/bin/open";
/// Measures a simulator's data folder.
const DU: &str = "/usr/bin/du";
/// Measuring a large simulator can take a while.
const DU_TIMEOUT: Duration = Duration::from_secs(60);
/// Booting can take a while on a cold Mac.
const BOOT_TIMEOUT: Duration = Duration::from_secs(120);
/// Everything else is quick: a hung screenshot must not stall the tab.
pub(crate) const TIMEOUT: Duration = Duration::from_secs(15);
/// A served call takes 30 to 90 ms; one that takes this long is lost.
pub(crate) const SERVE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long whether AXe works is believed: the tab asks every 3 s, and an
/// AXe installed meanwhile is found within this.
const AXE_RECHECK: Duration = Duration::from_secs(30);
/// `log show` over a long look back reads a lot.
const LOG_TIMEOUT: Duration = Duration::from_secs(60);
/// The most log lines kept while reading, the latest.
const LOG_KEEP: usize = 2000;
/// Crash reports read at most, the newest first.
const MAX_REPORTS: usize = 500;
/// Crash reports of the device answered at most; reading stops there.
const MAX_FOUND: usize = 5;
/// A longer output line is cut.
const MAX_LINE: usize = 16 << 10;
/// What a failing program says is kept up to this, its end.
const MAX_SAID: usize = 4 << 10;
/// A bigger crash report is skipped.
const MAX_REPORT_BYTES: u64 = 4 << 20;
/// Homebrew may update itself and build first.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);
/// How long Instruments may take besides the recording itself, to start
/// and to save it.
const RECORD_GRACE: Duration = Duration::from_secs(60);
/// How long one export of a recording may take.
const EXPORT_TIMEOUT: Duration = Duration::from_secs(120);
/// Followed lines waiting for the core; `log stream` waits when it is full.
const FOLLOW_BUFFER: usize = 256;
/// A bigger export is not read: a shorter recording is.
const MAX_EXPORT: u64 = 64 << 20;
/// How long a whole profile may take besides the recording itself: start,
/// save, the table of contents and every table's export and reading.
const PROFILE_GRACE: Duration = Duration::from_secs(240);

/// The real [`Simulators`].
#[derive(Debug, Default)]
pub struct XcodeSimulators {
    /// Each running device's screen in points, from AXe, for taps.
    points: Mutex<HashMap<DeviceId, (f64, f64)>>,
    /// The AXe that last answered `--version`, and when that was asked.
    axe: Mutex<Option<(Instant, Option<PathBuf>)>>,
    /// Held while AXe is looked for, so calls at once look once.
    probing: tokio::sync::Mutex<()>,
    /// Held while Homebrew installs AXe, so a second press waits for it.
    installing: tokio::sync::Mutex<()>,
    /// Two `axe serve` per running device, for frames and for input (and
    /// the key that keeps input warm).
    serves: std::sync::Arc<serve::Serves>,
    /// Whether Xcode has its MCP bridge, and when that was asked.
    bridge: Mutex<Option<(Instant, bool)>>,
    /// Held while the bridge is looked for, so calls at once look once.
    bridging: tokio::sync::Mutex<()>,
    /// The finger the person holds on each device, and its screen.
    touches: touch::Touches,
    /// The Simulator tab's frames, one stream per device shown.
    streams: stream::Streams,
    /// The devices the tab shows, their input kept warm.
    warm: warm::Warm,
    /// Touches straight through SimulatorKit, AXe's path the fallback.
    hid: hid::Hid,
    /// The frames seen when each device's held finger went down, to tell
    /// at its lift whether the screen answered the gesture.
    began: Mutex<HashMap<DeviceId, stream::Seen>>,
    /// Set once AXe helpers an earlier Ovra left running were looked for.
    reaped: std::sync::Once,
}

impl XcodeSimulators {
    pub fn new() -> Self {
        Self::default()
    }

    async fn simctl(&self, args: Vec<String>) -> Result<Vec<u8>> {
        run(Path::new(XCRUN), args, TIMEOUT).await
    }

    /// The frames as they were before `input`, for a gesture that starts
    /// with it; a held finger's are kept for its lift.
    fn seen_before(&self, device: &DeviceId, input: &SimInput) -> Option<stream::Seen> {
        match input {
            SimInput::Touch { phase, .. } => {
                let mut began = self.began.lock().unwrap_or_else(PoisonError::into_inner);
                match phase {
                    TouchPhase::Down => {
                        match self.streams.frames(device) {
                            Some(seen) => began.insert(device.clone(), seen),
                            None => began.remove(device),
                        };
                        None
                    }
                    TouchPhase::Move => None,
                    TouchPhase::Up => began.remove(device),
                }
            }
            _ => self.streams.frames(device),
        }
    }

    /// Tells the touch path, once a gesture ended, whether the shown screen
    /// changed within [`hid::SETTLE`]; a device not shown is not judged.
    fn check_answered(&self, device: &DeviceId, input: &SimInput, seen: Option<stream::Seen>) {
        let ended = !matches!(
            input,
            SimInput::Touch {
                phase: TouchPhase::Down | TouchPhase::Move,
                ..
            }
        );
        let Some(seen) = seen.filter(|_| ended) else {
            return;
        };
        let (hid, device) = (self.hid.clone(), device.clone());
        tokio::spawn(async move {
            let changed = seen.changed(hid::SETTLE).await;
            hid.answered(&device, changed);
        });
    }

    /// The AXe command `args` for `device` through its serve process, else
    /// on its own.
    async fn axe_on(&self, device: &DeviceId, args: Vec<String>) -> Result<()> {
        let axe = self.working_axe().await.ok_or_else(no_axe)?;
        match self
            .serves
            .call(&axe, device, Lane::Input, &args, SERVE_TIMEOUT)
            .await
        {
            Ok(_) => Ok(()),
            Err(serve::Failed::Refused(said)) => Err(ProtocolError::new(
                ErrorCode::Internal,
                said.chars().take(300).collect::<String>(),
            )),
            // It may have run: never twice.
            Err(serve::Failed::Lost) => Err(ProtocolError::new(
                ErrorCode::Internal,
                "AXe did not answer: look at the screen before trying again",
            )),
            Err(serve::Failed::Unservable | serve::Failed::NotStarted) => {
                run(&axe, args, TIMEOUT).await.map(drop)
            }
        }
    }

    /// A PNG of the screen through AXe's serve, about 13 times faster than
    /// simctl; `None` when AXe or its serve does not work.
    async fn served_png(&self, device: &DeviceId) -> Option<Vec<u8>> {
        let axe = self.working_axe().await?;
        let file = shot_file();
        let args = args::axe_screenshot(device, &file);
        let taken = self
            .serves
            .call(&axe, device, Lane::Frames, &args, SERVE_TIMEOUT)
            .await;
        let png = tokio::fs::read(&file).await;
        // Removing what may not exist: nothing to report.
        let _ = tokio::fs::remove_file(&file).await;
        taken.ok()?;
        png.ok()
    }

    async fn axe(&self, args: Vec<String>) -> Result<Vec<u8>> {
        let axe = self.working_axe().await.ok_or_else(no_axe)?;
        run(&axe, args, TIMEOUT).await
    }

    /// Whether `xcrun` finds Xcode's MCP bridge (Xcode 26.3 or later),
    /// asked again after [`AXE_RECHECK`] like AXe.
    async fn has_bridge(&self) -> bool {
        let _one = self.bridging.lock().await;
        let cached = *self.bridge.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((asked, has)) = cached
            && asked.elapsed() < AXE_RECHECK
        {
            return has;
        }
        let has = run(Path::new(XCRUN), args::find_bridge(), TIMEOUT)
            .await
            .is_ok();
        *self.bridge.lock().unwrap_or_else(PoisonError::into_inner) = Some((Instant::now(), has));
        has
    }

    /// The first AXe found that starts. One found is kept while its file
    /// is there: looking again starts every candidate (a version manager's
    /// shim takes a while to fail), and every frame and tap waited on it
    /// each [`AXE_RECHECK`]. None found is looked for again after that.
    async fn working_axe(&self) -> Option<PathBuf> {
        let kept = |cached: Option<(Instant, Option<PathBuf>)>| match cached {
            Some((_, Some(axe))) if axe.is_file() => Some(Some(axe)),
            Some((asked, None)) if asked.elapsed() < AXE_RECHECK => Some(None),
            _ => None,
        };
        let cached = || {
            self.axe
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        };
        if let Some(axe) = kept(cached()) {
            return axe;
        }
        let _one = self.probing.lock().await;
        if let Some(axe) = kept(cached()) {
            return axe;
        }
        let axe = first_working(axe_candidates()).await;
        *self.axe.lock().unwrap_or_else(PoisonError::into_inner) =
            Some((Instant::now(), axe.clone()));
        axe
    }

    /// Refuses unless the element at `at` is a password field.
    async fn password_field(
        &self,
        device: &DeviceId,
        at: (u16, u16),
        size: (f64, f64),
    ) -> Result<()> {
        let out = self.axe(args::describe_at(device, at, size)).await?;
        if parse::password_field(&out) {
            Ok(())
        } else {
            Err(ProtocolError::new(
                ErrorCode::Conflict,
                "there is no password field at that point: Ovra types the password only into one",
            ))
        }
    }

    /// The device's screen in points, asked of AXe once per device.
    async fn points(&self, device: &DeviceId) -> Result<(f64, f64)> {
        if let Some(size) = self.lock().get(device) {
            return Ok(*size);
        }
        // `displays` through serve answers in ~50 ms; describing the whole
        // screen took 3 s on a Mac (2026-12-06), so it is only the fallback.
        let shown = self
            .serves
            .call(
                &self.working_axe().await.ok_or_else(no_axe)?,
                device,
                serve::Lane::Input,
                &args::displays(device),
                SERVE_TIMEOUT,
            )
            .await;
        if let Some(size) = shown.ok().and_then(|d| touch::points(&d)) {
            self.lock().insert(device.clone(), size);
            return Ok(size);
        }
        let out = self.axe(args::describe(device)).await?;
        let size = parse::points(&out).ok_or_else(|| {
            ProtocolError::new(ErrorCode::Internal, "AXe did not say how big the screen is")
        })?;
        self.lock().insert(device.clone(), size);
        Ok(size)
    }

    /// Ends what this Ovra runs for `device`: AXe's serves and video
    /// stream, the warm lane, held touches.
    fn forget(&self, device: &DeviceId) {
        self.lock().remove(device);
        self.serves.forget(device);
        self.streams.forget(device);
        self.warm.forget(device);
        self.touches.forget(device);
        self.hid.forget(device);
        self.began
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<DeviceId, (f64, f64)>> {
        self.points.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Simulators for XcodeSimulators {
    fn find(&self) -> BoxFuture<'_, Result<SimFound>> {
        Box::pin(async move {
            if !cfg!(target_os = "macos") || !Path::new(XCRUN).is_file() {
                return Ok(SimFound::default());
            }
            // No Xcode (only the command line tools) or no iOS platform:
            // nothing to show, not an error.
            let Ok(out) = self.simctl(args::list()).await else {
                return Ok(SimFound::default());
            };
            let devices = parse::devices(&out);
            // A simulator stopped elsewhere (Device Hub, a shell) leaves
            // its AXe helpers holding memory: they end with it
            // (`docs/specs/computer-limits.md`).
            for device in devices.iter().filter(|d| !d.booted) {
                self.forget(&device.id);
            }
            Ok(SimFound {
                available: true,
                touch: self.working_axe().await.is_some(),
                devices,
                xcode_tools: self.has_bridge().await,
            })
        })
    }

    fn boot<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.lock().remove(device);
            // A grab of its screen that failed while it was down may work now.
            self.streams.forget(device);
            // `bootstatus -b` boots when needed and waits until it is up; a
            // running simulator answers at once.
            run(Path::new(XCRUN), args::boot(device), BOOT_TIMEOUT)
                .await
                .map(drop)
        })
    }

    fn shutdown<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.forget(device);
            match self.simctl(args::shutdown(device)).await {
                // simctl refuses a simulator that is not running: it is down.
                Err(e) if e.message.contains("current state: Shutdown") => Ok(()),
                other => other.map(drop),
            }
        })
    }

    fn screen<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>> {
        Box::pin(async move {
            let png = match self.served_png(device).await {
                Some(png) => png,
                None => {
                    let file = shot_file();
                    let taken = self.simctl(args::screenshot(device, &file)).await;
                    let png = tokio::fs::read(&file).await;
                    // Removing what may not exist: nothing to report.
                    let _ = tokio::fs::remove_file(&file).await;
                    taken?;
                    png.map_err(|e| {
                        ProtocolError::new(ErrorCode::Internal, format!("no screenshot came: {e}"))
                    })?
                }
            };
            let (width, height) = parse::png_size(&png).ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::Internal,
                    "the simulator's screenshot is not a PNG",
                )
            })?;
            Ok(SimScreen {
                png: base64::engine::general_purpose::STANDARD.encode(&png),
                width,
                height,
            })
        })
    }

    fn frame<'a>(&'a self, device: &'a DeviceId, after: u64) -> BoxFuture<'a, Result<SimFrame>> {
        Box::pin(async move {
            let axe = self.working_axe().await;
            if let Some(axe) = &axe {
                // Before this Ovra's first helper: an earlier one's would
                // refuse it the device.
                let mut first = false;
                self.reaped.call_once(|| first = true);
                if first {
                    reap::reap().await;
                }
                // Only AXe's input waits after a pause; touches that go
                // straight through SimulatorKit need no warming.
                if !self.hid.works(device) {
                    self.warm.keep(&self.serves, axe.clone(), device);
                }
            }
            if let Some(frame) = self.streams.frame(axe.as_deref(), device, after).await {
                return Ok(frame);
            }
            self.screen(device).await.map(SimFrame::from)
        })
    }

    fn window<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // The Xcode in use first (`xcode-select -p`), then any in /Applications.
            let selected = run(Path::new(XCODE_SELECT), vec!["-p".into()], TIMEOUT)
                .await
                .ok()
                .map(|out| PathBuf::from(String::from_utf8_lossy(&out).trim()));
            let app = simulator_app(selected, Path::new("/Applications")).ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::Unavailable,
                    "Xcode's Simulator (or Device Hub) was not found: open Xcode once, or pick it with xcode-select",
                )
            })?;
            run(Path::new(OPEN), args::window(&app, device), TIMEOUT)
                .await
                .map(drop)
        })
    }

    fn input<'a>(&'a self, device: &'a DeviceId, input: &'a SimInput) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            input.check()?;
            if let Some(steps) = hid::steps(input) {
                let seen = self.seen_before(device, input);
                match self.hid.send(device, &steps).await {
                    hid::Sent::All => {
                        self.check_answered(device, input, seen);
                        return Ok(());
                    }
                    hid::Sent::Part => {
                        return Err(ProtocolError::new(
                            ErrorCode::Internal,
                            "the simulator stopped taking touches part way",
                        ));
                    }
                    hid::Sent::Nothing => {}
                }
            }
            let size = match input {
                SimInput::Tap { .. } | SimInput::Swipe { .. } | SimInput::Touch { .. } => {
                    self.points(device).await?
                }
                SimInput::Text { .. } | SimInput::Key { .. } | SimInput::Home => (0.0, 0.0),
            };
            if let SimInput::Touch { phase, x, y } = input {
                let axe = self.working_axe().await.ok_or_else(no_axe)?;
                return self
                    .touches
                    .touch(&self.serves, &axe, device, *phase, (*x, *y), size)
                    .await;
            }
            self.axe_on(device, args::input(device, input, size)).await
        })
    }

    fn install_axe(&self) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move {
            let _one = self.installing.lock().await;
            if self.working_axe().await.is_some() {
                return Ok(());
            }
            let brew = BREWS
                .iter()
                .map(PathBuf::from)
                .find(|b| b.is_file())
                .ok_or_else(|| {
                    ProtocolError::new(
                        ErrorCode::Unavailable,
                        "installing AXe needs Homebrew (brew.sh)",
                    )
                })?;
            run(
                &brew,
                vec!["install".into(), AXE_FORMULA.into()],
                INSTALL_TIMEOUT,
            )
            .await
            .map_err(|e| {
                ProtocolError::new(
                    e.code,
                    format!("Homebrew could not install AXe: {}", e.message),
                )
            })?;
            // Look again now, not after the cached answer runs out.
            *self.axe.lock().unwrap_or_else(PoisonError::into_inner) = None;
            match self.working_axe().await {
                Some(_) => Ok(()),
                None => Err(ProtocolError::new(
                    ErrorCode::Internal,
                    "AXe was installed but does not start",
                )),
            }
        })
    }

    fn install<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
        app: &'a Path,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let app = inside(root, app)?;
            run(Path::new(XCRUN), args::install(device, &app), BOOT_TIMEOUT)
                .await
                .map(drop)
        })
    }

    fn launch<'a>(&'a self, device: &'a DeviceId, bundle: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move { self.simctl(args::launch(device, bundle)).await.map(drop) })
    }

    fn type_password<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
        value: &'a SecretValue,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let tap = SimInput::Tap { x: at.0, y: at.1 };
            tap.check()?;
            let size = self.points(device).await?;
            self.password_field(device, at, size).await?;
            self.axe(args::input(device, &tap, size)).await?;
            // The tap may have moved the screen: type only if the field is
            // still there.
            self.password_field(device, at, size).await?;
            let axe = self.working_axe().await.ok_or_else(no_axe)?;
            run_with(
                &axe,
                args::type_stdin(device),
                TIMEOUT,
                Some(value.expose().as_bytes()),
            )
            .await
            .map(drop)
            // What AXe said could quote what it was given.
            .map_err(|_| ProtocolError::new(ErrorCode::Internal, "AXe could not type the password"))
        })
    }

    fn logs<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimLogQuery,
    ) -> BoxFuture<'a, Result<SimLogs>> {
        Box::pin(async move {
            let app = match &query.bundle {
                Some(bundle) => {
                    let out = self.simctl(look::app_container(device, bundle)).await?;
                    let path = String::from_utf8_lossy(&out).trim().to_owned();
                    if !path.starts_with('/') || path.contains(['"', '\\', '\n']) {
                        return Err(ProtocolError::new(
                            ErrorCode::NotFound,
                            format!("{bundle} is not installed on this simulator"),
                        ));
                    }
                    Some(path)
                }
                None => None,
            };
            let predicate = look::predicate(query, app.as_deref());
            let (lines, dropped) = run_lines(
                Path::new(XCRUN),
                look::log_show(device, query, predicate),
                LOG_TIMEOUT,
                LOG_KEEP,
            )
            .await?;
            Ok(SimLogs {
                lines: lines.iter().filter_map(|l| look::log_line(l)).collect(),
                dropped: u32::try_from(dropped).unwrap_or(u32::MAX),
            })
        })
    }

    fn data_bytes<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<Option<u64>>> {
        Box::pin(async move {
            let Some(home) = std::env::var_os("HOME") else {
                return Ok(None);
            };
            let dir = look::device_data(Path::new(&home), device);
            if !cfg!(target_os = "macos") || !dir.is_dir() {
                return Ok(None);
            }
            let args = vec!["-sk".to_owned(), dir.to_string_lossy().into_owned()];
            let Ok(out) = run(Path::new(DU), args, DU_TIMEOUT).await else {
                return Ok(None);
            };
            Ok(parse::du_bytes(&String::from_utf8_lossy(&out)))
        })
    }

    fn erase<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.forget(device);
            self.simctl(args::erase(device)).await.map(drop)
        })
    }

    fn crashes<'a>(
        &'a self,
        device: &'a DeviceId,
        seconds: u32,
    ) -> BoxFuture<'a, Result<Vec<SimCrash>>> {
        Box::pin(async move {
            let Some(home) = std::env::var_os("HOME") else {
                return Ok(Vec::new());
            };
            let dir = look::reports_dir(Path::new(&home));
            let device = device.clone();
            let read = tokio::task::spawn_blocking(move || {
                crashes_in(&dir, &device, Duration::from_secs(u64::from(seconds)))
            });
            tokio::time::timeout(TIMEOUT, read)
                .await
                .map_err(|_| {
                    ProtocolError::new(ErrorCode::Internal, "reading crash reports took too long")
                })?
                .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))
        })
    }

    fn tree<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimTree>> {
        Box::pin(async move {
            let out = self.axe(args::describe(device)).await?;
            look::tree(&out).ok_or_else(|| {
                ProtocolError::new(ErrorCode::Internal, "AXe did not describe the screen")
            })
        })
    }

    fn label_at<'a>(
        &'a self,
        device: &'a DeviceId,
        at: (u16, u16),
    ) -> BoxFuture<'a, Result<String>> {
        Box::pin(async move {
            let size = self.points(device).await?;
            let out = self.axe(args::describe_at(device, at, size)).await?;
            Ok(data::label(&out))
        })
    }

    fn save_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        root: &'a Path,
        before_restore: bool,
    ) -> BoxFuture<'a, Result<SavedAppData>> {
        Box::pin(async move {
            let printed = self.simctl(data::container(device, bundle)).await?;
            let container = data::checked_container(&printed, device)?;
            let dir = data::app_dir(root, device, bundle);
            let (id, folder) = data::new_folder(&dir, before_restore).await?;
            let copied = run(
                data::cp(),
                data::copy(&container, &data::saved_data(&folder)),
                data::COPY_TIMEOUT,
            )
            .await;
            if let Err(e) = copied {
                let _ = tokio::fs::remove_dir_all(&folder).await;
                return Err(e);
            }
            // A copy made before a restore waits: the restore may be of the
            // oldest one kept.
            if !before_restore {
                data::prune(&dir).await;
            }
            data::listed(bundle, &id).ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::Internal,
                    "the copy was not named as Ovra names them",
                )
            })
        })
    }

    fn saved_data<'a>(
        &'a self,
        device: &'a DeviceId,
        root: &'a Path,
    ) -> BoxFuture<'a, Result<Vec<SavedAppData>>> {
        Box::pin(async move { Ok(data::list(root, device).await) })
    }

    fn restore_data<'a>(
        &'a self,
        device: &'a DeviceId,
        bundle: &'a str,
        root: &'a Path,
        id: &'a str,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let saved = data::saved_data(&data::copy_folder(root, device, bundle, id)?);
            // An app that is not running is fine.
            let _ = self.simctl(data::terminate(device, bundle)).await;
            let printed = self.simctl(data::container(device, bundle)).await?;
            let container = data::checked_container(&printed, device)?;
            data::empty(&container).await?;
            run(
                data::cp(),
                data::copy_into(&saved, &container),
                data::COPY_TIMEOUT,
            )
            .await?;
            data::prune(&data::app_dir(root, device, bundle)).await;
            Ok(())
        })
    }

    fn set<'a>(
        &'a self,
        device: &'a DeviceId,
        setting: &'a SimSetting,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            setting.check()?;
            let args = look::setting(device, setting);
            let input = match setting {
                SimSetting::Push { payload, .. } => Some(payload.as_bytes()),
                _ => None,
            };
            run_with(Path::new(XCRUN), args, TIMEOUT, input)
                .await
                .map(drop)
        })
    }

    fn follow<'a>(
        &'a self,
        device: &'a DeviceId,
    ) -> BoxFuture<'a, Result<tokio::sync::mpsc::Receiver<SimLogLine>>> {
        Box::pin(async move {
            let (send, receive) = tokio::sync::mpsc::channel(FOLLOW_BUFFER);
            Self::stream(device, send)?;
            Ok(receive)
        })
    }

    fn profile<'a>(
        &'a self,
        device: &'a DeviceId,
        query: &'a SimProfileQuery,
    ) -> BoxFuture<'a, Result<SimProfile>> {
        Box::pin(async move {
            query.check()?;
            let seconds = Duration::from_secs(u64::from(query.seconds));
            // Dropping the work on time kills xctrace (`kill_on_drop`) and
            // removes the temporary folder.
            tokio::time::timeout(seconds + PROFILE_GRACE, self.record(device, query))
                .await
                .map_err(|_| ProtocolError::new(ErrorCode::Internal, "Instruments took too long"))?
        })
    }
}

impl XcodeSimulators {
    /// [`Simulators::follow`]: `log stream` until `send` is closed or it
    /// ends (the simulator stopped).
    fn stream(
        device: &DeviceId,
        send: tokio::sync::mpsc::Sender<SimLogLine>,
    ) -> Result<tokio::task::JoinHandle<()>> {
        let path: OsString = ovra_services::child_path::absolute(std::env::var_os("PATH"));
        let mut command = Command::new(XCRUN);
        command
            .args(look::log_stream(device))
            .env("PATH", path)
            .current_dir(std::env::temp_dir())
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let mut child = command.spawn().map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start xcrun: {e}"),
            )
        })?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| ProtocolError::new(ErrorCode::Internal, "log stream has no output"))?;
        Ok(tokio::spawn(async move {
            // Dropped at the end, which stops `log stream`.
            let _child = child;
            let mut reader = tokio::io::BufReader::new(stdout);
            let mut line = Vec::new();
            loop {
                line.clear();
                tokio::select! {
                    () = send.closed() => return,
                    read = capped_line(&mut reader, &mut line) => match read {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    },
                }
                if let Some(parsed) = look::log_line(&line)
                    && send.send(parsed).await.is_err()
                {
                    return;
                }
            }
        }))
    }

    /// [`Simulators::profile`], without its overall time limit.
    async fn record(&self, device: &DeviceId, query: &SimProfileQuery) -> Result<SimProfile> {
        let listed = self.simctl(profile::services(device)).await?;
        let pid =
            profile::pid(&String::from_utf8_lossy(&listed), &query.bundle).ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    format!(
                        "{} is not running on this simulator: start it with simulator_launch",
                        query.bundle
                    ),
                )
            })?;
        let container = self
            .simctl(look::app_container(device, &query.bundle))
            .await?;
        // Read first: a pid given to another process after this shows up
        // as a different start after the recording.
        let started = run(Path::new(PS), profile::started(pid), TIMEOUT).await?;
        let program = run(Path::new(PS), profile::program(pid), TIMEOUT).await?;
        if !profile::in_container(
            &String::from_utf8_lossy(&program),
            &String::from_utf8_lossy(&container),
        ) {
            return Err(ProtocolError::new(
                ErrorCode::Forbidden,
                format!(
                    "{} on this simulator is not an app installed there",
                    query.bundle
                ),
            ));
        }
        // Removed with everything in it when the answer is read.
        let dir = tempfile::Builder::new()
            .prefix("ovra-profile-")
            .tempdir()
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?;
        let trace = dir.path().join("recording.trace");
        let seconds = Duration::from_secs(u64::from(query.seconds));
        let record = profile::record(device, query.kind, pid, query.seconds, &trace);
        run(Path::new(XCRUN), record, seconds + RECORD_GRACE).await?;
        // The pid went to another process meanwhile: what was recorded is
        // not the app's.
        let still = run(Path::new(PS), profile::started(pid), TIMEOUT).await?;
        if still != started {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                format!("{} stopped while it was recorded", query.bundle),
            ));
        }
        let toc = run(Path::new(XCRUN), profile::toc(&trace), EXPORT_TIMEOUT).await?;
        let schemas = profile::wanted(query.kind, profile::schemas(&toc));
        if schemas.is_empty() {
            return Err(ProtocolError::new(
                ErrorCode::Internal,
                "Instruments recorded nothing to read",
            ));
        }
        let mut found = SimProfile::default();
        for (i, schema) in schemas.into_iter().enumerate() {
            let out = dir.path().join(format!("table-{i}.xml"));
            let export = profile::table(&trace, &schema, &out);
            run(Path::new(XCRUN), export, EXPORT_TIMEOUT).await?;
            let kind = query.kind;
            let until = Instant::now() + EXPORT_TIMEOUT;
            let read = tokio::task::spawn_blocking(move || {
                read_export(&out, kind, &schema, MAX_EXPORT, until)
            })
            .await
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e.to_string()))?
            .map_err(|e| ProtocolError::new(ErrorCode::Internal, e))?;
            match read {
                Read::Hot(hot, total_ms) => {
                    found.hot = hot;
                    found.total_ms = total_ms;
                }
                Read::Table(table) => found.tables.push(table),
            }
        }
        Ok(found)
    }
}

/// What one export of a recording holds.
#[derive(Debug)]
enum Read {
    Hot(Vec<ovra_services::protocol::simulator::SimHotFunction>, f64),
    Table(ovra_services::protocol::simulator::SimTable),
}

/// Reads the export at `path`, refusing one over `most` bytes and giving
/// up at `until` (the reading stops then, not only the wait for it).
fn read_export(
    path: &Path,
    kind: SimProfileKind,
    schema: &str,
    most: u64,
    until: Instant,
) -> std::result::Result<Read, String> {
    let file =
        std::fs::File::open(path).map_err(|e| format!("Instruments wrote no export: {e}"))?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size > most {
        return Err("the recording is too big to read: record fewer seconds".to_owned());
    }
    let input = std::io::BufReader::new(file);
    if kind == SimProfileKind::Time {
        profile::hot(input, until).map(|(hot, total)| Read::Hot(hot, total))
    } else {
        profile::summary(schema, input, until).map(Read::Table)
    }
}

/// The app that shows simulators inside the Xcode in use (`selected`, its
/// `Developer` folder), else inside the newest-named `Xcode*.app` in `apps`:
/// Simulator.app up to Xcode 26, DeviceHub.app (in `Contents/Applications`)
/// from Xcode 27, which has no Simulator.app.
fn simulator_app(selected: Option<PathBuf>, apps: &Path) -> Option<PathBuf> {
    let in_developer = |dev: &Path| {
        let contents = dev.parent().map(Path::to_path_buf);
        [
            Some(dev.join("Applications/Simulator.app")),
            contents.map(|c| c.join("Applications/DeviceHub.app")),
        ]
        .into_iter()
        .flatten()
        .find(|app| app.is_dir())
    };
    if let Some(app) = selected
        .filter(|d| d.is_absolute())
        .and_then(|dev| in_developer(&dev))
    {
        return Some(app);
    }
    let mut xcodes: Vec<PathBuf> = std::fs::read_dir(apps)
        .ok()?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("Xcode") && n.ends_with(".app"))
        })
        .collect();
    xcodes.sort();
    xcodes
        .into_iter()
        .rev()
        .find_map(|x| in_developer(&x.join("Contents/Developer")))
}

/// A fresh file in the temporary folder for one screenshot: a launched
/// app's working folder is the read-only `/`, its bundle is read-only too.
fn shot_file() -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("ovra-simulator-{}-{n}.png", std::process::id()))
}

/// Where Homebrew puts itself on Apple silicon and on Intel Macs.
const BREWS: [&str; 2] = ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"];

/// The AXe formula (GPL-3.0-only): Ovra runs the person's install of it and
/// never ships or downloads it itself.
const AXE_FORMULA: &str = "cameroncooke/axe/axe";

/// Every `axe` on the login shell's `PATH`, then where Homebrew puts it.
fn axe_candidates() -> Vec<PathBuf> {
    let path = ovra_services::child_path::or_inherited(std::env::var_os("PATH"));
    let mut dirs: Vec<PathBuf> = path
        .map(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    let mut found: Vec<PathBuf> = Vec::new();
    for axe in dirs.into_iter().map(|d| d.join("axe")) {
        if axe.is_file() && !found.contains(&axe) {
            found.push(axe);
        }
    }
    found
}

/// The first of `candidates` that answers `--version`: a version manager's
/// shim (mise, asdf) with no version set is on `PATH` but fails.
async fn first_working(candidates: Vec<PathBuf>) -> Option<PathBuf> {
    for axe in candidates {
        if run(&axe, vec!["--version".into()], Duration::from_secs(2))
            .await
            .is_ok()
        {
            return Some(axe);
        }
    }
    None
}

/// `app` under `root` as a real path, when it is a folder and nothing on
/// the way from `root` to it is a symbolic link.
fn inside(root: &Path, app: &Path) -> Result<PathBuf> {
    let refused = || {
        ProtocolError::new(
            ErrorCode::Forbidden,
            "the app must be a folder inside your work dir, with no link on the way",
        )
    };
    let mut at = root.canonicalize().map_err(|_| refused())?;
    for part in app.components() {
        let std::path::Component::Normal(part) = part else {
            return Err(refused());
        };
        at.push(part);
        let kind = std::fs::symlink_metadata(&at)
            .map_err(|_| refused())?
            .file_type();
        if kind.is_symlink() {
            return Err(refused());
        }
    }
    if at.is_dir() { Ok(at) } else { Err(refused()) }
}

fn no_axe() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Unavailable,
        "taps and typing need AXe, and it is not installed or does not start: brew install cameroncooke/axe/axe",
    )
}

/// The crash reports in `dir` of apps on `device`, written in the last
/// `within`, newest first. A folder that does not read has none.
fn crashes_in(dir: &Path, device: &DeviceId, within: Duration) -> Vec<SimCrash> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let now = std::time::SystemTime::now();
    let mut reports: Vec<(std::time::SystemTime, PathBuf, String)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            // Only plain files: a link could point anywhere.
            let meta = e.metadata().ok().filter(|m| m.is_file())?;
            let when = meta.modified().ok()?;
            let fresh = now.duration_since(when).map_or(true, |age| age <= within);
            (name.ends_with(".ips") && fresh && meta.len() <= MAX_REPORT_BYTES)
                .then(|| (when, e.path(), name))
        })
        .collect();
    reports.sort_by_key(|r| std::cmp::Reverse(r.0));
    reports
        .into_iter()
        .take(MAX_REPORTS)
        .filter_map(|(_, path, name)| {
            let ips = read_report(&path)?;
            look::crash(&name, &ips, device)
        })
        .take(MAX_FOUND)
        .collect()
}

/// The report at `path`: only a plain file, the same one that was listed
/// (a link swapped in meanwhile is refused), at most [`MAX_REPORT_BYTES`].
fn read_report(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let listed = std::fs::symlink_metadata(path).ok()?;
    if !listed.is_file() {
        return None;
    }
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    // Not a link swapped in meanwhile, and never waiting on a pipe.
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        open.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = open.open(path).ok()?;
    let opened = file.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if (listed.dev(), listed.ino()) != (opened.dev(), opened.ino()) {
            return None;
        }
    }
    if !opened.is_file() {
        return None;
    }
    let mut ips = Vec::new();
    file.take(MAX_REPORT_BYTES + 1).read_to_end(&mut ips).ok()?;
    (ips.len() as u64 <= MAX_REPORT_BYTES).then_some(ips)
}

/// Runs `program` like [`run`], keeping only the last `keep` lines of its
/// output as they come, so a long log does not fill memory.
async fn run_lines(
    program: &Path,
    args: Vec<String>,
    timeout: Duration,
    keep: usize,
) -> Result<(std::collections::VecDeque<Vec<u8>>, usize)> {
    let path: OsString = ovra_services::child_path::absolute(std::env::var_os("PATH"));
    let mut command = Command::new(program);
    command
        .args(&args)
        .env("PATH", path)
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let read = async {
        let mut child = command.spawn()?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| std::io::Error::other("no output"))?;
        let stderr = child.stderr.take();
        let errors = async {
            use tokio::io::AsyncReadExt as _;
            let mut said = Vec::new();
            if let Some(stderr) = stderr {
                // Read to its end, so the program never waits on a full
                // pipe, keeping only the end.
                let mut stderr = stderr;
                let mut chunk = [0u8; 4096];
                while let Ok(n) = stderr.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    said.extend_from_slice(&chunk[..n]);
                    let over = said.len().saturating_sub(MAX_SAID);
                    said.drain(..over);
                }
            }
            said
        };
        let output = async {
            let mut lines = std::collections::VecDeque::with_capacity(keep.min(256));
            let mut dropped = 0;
            let mut reader = tokio::io::BufReader::new(stdout);
            let mut line = Vec::new();
            while capped_line(&mut reader, &mut line).await? > 0 {
                if lines.len() == keep {
                    lines.pop_front();
                    dropped += 1;
                }
                lines.push_back(std::mem::take(&mut line));
            }
            Ok::<_, std::io::Error>((lines, dropped))
        };
        let (lines, said) = tokio::join!(output, errors);
        let lines = lines?;
        let status = child.wait().await?;
        Ok::<_, std::io::Error>((status, lines, said))
    };
    let (status, lines, said) = tokio::time::timeout(timeout, read)
        .await
        .map_err(|_| {
            ProtocolError::new(ErrorCode::Internal, "the simulator did not answer in time")
        })?
        .map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start {}: {e}", program.display()),
            )
        })?;
    if status.success() {
        return Ok(lines);
    }
    let said = String::from_utf8_lossy(&said);
    let said = said.trim().lines().last().unwrap_or("it failed");
    Err(ProtocolError::new(
        ErrorCode::Internal,
        said.chars().take(300).collect::<String>(),
    ))
}

/// Reads one line into `line`, keeping at most [`MAX_LINE`] bytes of it,
/// so one endless line cannot fill memory; 0 at the end.
async fn capped_line<R>(reader: &mut R, line: &mut Vec<u8>) -> std::io::Result<usize>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    use tokio::io::AsyncBufReadExt as _;
    let mut total = 0;
    loop {
        let buf = reader.fill_buf().await?;
        if buf.is_empty() {
            return Ok(total);
        }
        let (n, ended) = match buf.iter().position(|&b| b == b'\n') {
            Some(at) => (at + 1, true),
            None => (buf.len(), false),
        };
        let room = MAX_LINE.saturating_sub(line.len());
        line.extend_from_slice(&buf[..n.min(room)]);
        reader.consume(n);
        total += n;
        if ended {
            return Ok(total);
        }
    }
}

/// Runs `program` without a shell and with only absolute `PATH` entries;
/// its standard output, or an error with what it wrote to standard error.
pub(crate) async fn run(program: &Path, args: Vec<String>, timeout: Duration) -> Result<Vec<u8>> {
    run_with(program, args, timeout, None).await
}

/// [`run`], writing `input` to the program's standard input.
async fn run_with(
    program: &Path,
    args: Vec<String>,
    timeout: Duration,
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let path: OsString = ovra_services::child_path::absolute(std::env::var_os("PATH"));
    let mut command = Command::new(program);
    command
        .args(&args)
        .env("PATH", path)
        // Not the app's `/`: whatever a tool writes beside it can be written.
        .current_dir(std::env::temp_dir())
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let output = async {
        let mut child = command.spawn()?;
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            stdin.write_all(input).await?;
            // Closed, so the program reads to the end.
            drop(stdin);
        }
        child.wait_with_output().await
    };
    let out = tokio::time::timeout(timeout, output)
        .await
        .map_err(|_| {
            ProtocolError::new(ErrorCode::Internal, "the simulator did not answer in time")
        })?
        .map_err(|e| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                format!("could not start {}: {e}", program.display()),
            )
        })?;
    if out.status.success() {
        return Ok(out.stdout);
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.trim().lines().last().unwrap_or("it failed");
    Err(ProtocolError::new(
        ErrorCode::Internal,
        said.chars().take(300).collect::<String>(),
    ))
}

#[cfg(test)]
mod tests;
