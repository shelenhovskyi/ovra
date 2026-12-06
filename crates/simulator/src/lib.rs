//! The iOS Simulator through the person's own tools (ADR 0023): Xcode's
//! `xcrun simctl` lists, boots and screenshots simulators, AXe (when
//! installed) taps, swipes and types. Both run as the person, without a
//! shell, with fixed arguments and a device id that is a UUID; Ovra never
//! installs either. Only macOS has them: elsewhere nothing is available.

mod args;
mod parse;
mod serve;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use ovra_core::protocol::secrets::SecretValue;
use ovra_core::protocol::simulator::{DeviceId, SimFound, SimInput, SimScreen};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{BoxFuture, Result, Simulators};
use tokio::io::AsyncWriteExt as _;
use tokio::process::Command;

/// Xcode's own launcher, at its fixed place.
const XCRUN: &str = "/usr/bin/xcrun";
/// Says which Xcode is in use.
const XCODE_SELECT: &str = "/usr/bin/xcode-select";
/// Opens applications on a Mac.
const OPEN: &str = "/usr/bin/open";
/// Booting can take a while on a cold Mac.
const BOOT_TIMEOUT: Duration = Duration::from_secs(120);
/// Everything else is quick: a hung screenshot must not stall the tab.
const TIMEOUT: Duration = Duration::from_secs(15);
/// A served call takes 30 to 90 ms; one that takes this long is lost.
const SERVE_TIMEOUT: Duration = Duration::from_secs(3);
/// How long whether AXe works is believed: the tab asks every 3 s, and an
/// AXe installed meanwhile is found within this.
const AXE_RECHECK: Duration = Duration::from_secs(30);
/// Homebrew may update itself and build first.
const INSTALL_TIMEOUT: Duration = Duration::from_secs(600);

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
    /// One `axe serve` per running device, for frames and input.
    serves: serve::Serves,
}

impl XcodeSimulators {
    pub fn new() -> Self {
        Self::default()
    }

    async fn simctl(&self, args: Vec<String>) -> Result<Vec<u8>> {
        run(Path::new(XCRUN), args, TIMEOUT).await
    }

    /// The AXe command `args` for `device` through its serve process, else
    /// on its own.
    async fn axe_on(&self, device: &DeviceId, args: Vec<String>) -> Result<()> {
        let axe = self.working_axe().await.ok_or_else(no_axe)?;
        match self.serves.call(&axe, device, &args, SERVE_TIMEOUT).await {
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
        let taken = self.serves.call(&axe, device, &args, SERVE_TIMEOUT).await;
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

    /// The first AXe found that starts, rechecked after [`AXE_RECHECK`].
    async fn working_axe(&self) -> Option<PathBuf> {
        let _one = self.probing.lock().await;
        let cached = self
            .axe
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some((asked, axe)) = cached
            && asked.elapsed() < AXE_RECHECK
        {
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
        let out = self.axe(args::describe(device)).await?;
        let size = parse::points(&out).ok_or_else(|| {
            ProtocolError::new(ErrorCode::Internal, "AXe did not say how big the screen is")
        })?;
        self.lock().insert(device.clone(), size);
        Ok(size)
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
            Ok(SimFound {
                available: true,
                touch: self.working_axe().await.is_some(),
                devices,
            })
        })
    }

    fn boot<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.lock().remove(device);
            // `bootstatus -b` boots when needed and waits until it is up; a
            // running simulator answers at once.
            run(Path::new(XCRUN), args::boot(device), BOOT_TIMEOUT)
                .await
                .map(drop)
        })
    }

    fn shutdown<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.lock().remove(device);
            self.serves.forget(device);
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
            let size = match input {
                SimInput::Tap { .. } | SimInput::Swipe { .. } => self.points(device).await?,
                SimInput::Text { .. } | SimInput::Key { .. } | SimInput::Home => (0.0, 0.0),
            };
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
    let path = ovra_core::child_path::or_inherited(std::env::var_os("PATH"));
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

/// Runs `program` without a shell and with only absolute `PATH` entries;
/// its standard output, or an error with what it wrote to standard error.
async fn run(program: &Path, args: Vec<String>, timeout: Duration) -> Result<Vec<u8>> {
    run_with(program, args, timeout, None).await
}

/// [`run`], writing `input` to the program's standard input.
async fn run_with(
    program: &Path,
    args: Vec<String>,
    timeout: Duration,
    input: Option<&[u8]>,
) -> Result<Vec<u8>> {
    let path: OsString = ovra_core::child_path::absolute(std::env::var_os("PATH"));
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
