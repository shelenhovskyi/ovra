//! The iOS Simulator through the person's own tools (ADR 0023): Xcode's
//! `xcrun simctl` lists, boots and screenshots simulators, AXe (when
//! installed) taps, swipes and types. Both run as the person, without a
//! shell, with fixed arguments and a device id that is a UUID; Ovra never
//! installs either. Only macOS has them: elsewhere nothing is available.

mod args;
mod parse;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use ovra_core::protocol::simulator::{DeviceId, SimFound, SimInput, SimScreen};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::{BoxFuture, Result, Simulators};
use tokio::process::Command;

/// Xcode's own launcher, at its fixed place.
const XCRUN: &str = "/usr/bin/xcrun";
/// Booting can take a while on a cold Mac.
const BOOT_TIMEOUT: Duration = Duration::from_secs(120);
/// Everything else is quick: a hung screenshot must not stall the tab.
const TIMEOUT: Duration = Duration::from_secs(15);

/// The real [`Simulators`].
#[derive(Debug, Default)]
pub struct XcodeSimulators {
    /// Each running device's screen in points, from AXe, for taps.
    points: Mutex<HashMap<DeviceId, (f64, f64)>>,
}

impl XcodeSimulators {
    pub fn new() -> Self {
        Self::default()
    }

    async fn simctl(&self, args: Vec<String>) -> Result<Vec<u8>> {
        run(Path::new(XCRUN), args, TIMEOUT).await
    }

    async fn axe(&self, args: Vec<String>) -> Result<Vec<u8>> {
        let axe = find_axe().ok_or_else(|| {
            ProtocolError::new(
                ErrorCode::Unavailable,
                "taps need AXe: brew install cameroncooke/axe/axe",
            )
        })?;
        run(&axe, args, TIMEOUT).await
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
                touch: find_axe().is_some(),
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
            match self.simctl(args::shutdown(device)).await {
                // simctl refuses a simulator that is not running: it is down.
                Err(e) if e.message.contains("current state: Shutdown") => Ok(()),
                other => other.map(drop),
            }
        })
    }

    fn screen<'a>(&'a self, device: &'a DeviceId) -> BoxFuture<'a, Result<SimScreen>> {
        Box::pin(async move {
            let png = self.simctl(args::screenshot(device)).await?;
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

    fn input<'a>(&'a self, device: &'a DeviceId, input: &'a SimInput) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            input.check()?;
            let size = match input {
                SimInput::Tap { .. } | SimInput::Swipe { .. } => self.points(device).await?,
                SimInput::Text { .. } | SimInput::Home => (0.0, 0.0),
            };
            self.axe(args::input(device, input, size)).await.map(drop)
        })
    }
}

/// AXe on the login shell's `PATH`, else where Homebrew puts it.
fn find_axe() -> Option<PathBuf> {
    let path = ovra_core::child_path::or_inherited(std::env::var_os("PATH"));
    let mut dirs: Vec<PathBuf> = path
        .map(|p| {
            std::env::split_paths(&p)
                .filter(|d| d.is_absolute())
                .collect()
        })
        .unwrap_or_default();
    dirs.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    dirs.into_iter()
        .map(|d| d.join("axe"))
        .find(|p| p.is_file())
}

/// Runs `program` without a shell and with only absolute `PATH` entries;
/// its standard output, or an error with what it wrote to standard error.
async fn run(program: &Path, args: Vec<String>, timeout: Duration) -> Result<Vec<u8>> {
    let path: OsString = ovra_core::child_path::absolute(std::env::var_os("PATH"));
    let mut command = Command::new(program);
    command
        .args(&args)
        .env("PATH", path)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    let out = tokio::time::timeout(timeout, command.output())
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
