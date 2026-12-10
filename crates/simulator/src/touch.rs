//! A finger the person holds on a simulator's screen, moved live: AXe's
//! selected input puts a contact down and answers its token; each move
//! with the token takes 1 to 3 ms in `axe serve` (measured on a Mac,
//! 2026-12-06), so the screen follows the pointer. A contact left down
//! keeps AXe's input broker busy, so a new down lifts the old one, a
//! finger no step came for in [`IDLE`] is lifted (the page that held it
//! went away), and a step whose serve died tries AXe on its own and says
//! so if that fails too.

use std::collections::HashMap;
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_services::Result;
use ovra_services::protocol::simulator::{DeviceId, TouchPhase};
use ovra_services::protocol::{ErrorCode, ProtocolError};
use serde_json::Value;

use crate::serve::{Failed, Lane, Serves};
use crate::{SERVE_TIMEOUT, TIMEOUT, args, run};

/// A held finger no step came for this long is lifted: the page that
/// held it reloaded or lost its connection.
pub(crate) const IDLE: Duration = Duration::from_secs(10);

#[derive(Debug, Default)]
struct Device {
    /// The held contact's token.
    token: Option<String>,
    /// Where the held contact is, on a screen of what size.
    at: ((u16, u16), (f64, f64)),
    /// Counts steps, so an idle lift knows no step came since.
    steps: u64,
    /// The active screen's id and UUID, from `axe displays`, asked once.
    screen: Option<Option<(u64, String)>>,
}

/// The held finger of each device; one step at a time per device.
#[derive(Debug)]
pub(crate) struct Touches {
    devices: Mutex<HashMap<DeviceId, Arc<tokio::sync::Mutex<Device>>>>,
    idle: Duration,
}

impl Default for Touches {
    fn default() -> Self {
        Self::with_idle(IDLE)
    }
}

impl Touches {
    pub(crate) fn with_idle(idle: Duration) -> Self {
        Self {
            devices: Mutex::default(),
            idle,
        }
    }

    fn device(&self, device: &DeviceId) -> Arc<tokio::sync::Mutex<Device>> {
        self.devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(device.clone())
            .or_default()
            .clone()
    }

    /// Forgets a device shut down: its broker went with it.
    pub(crate) fn forget(&self, device: &DeviceId) {
        self.devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
    }

    /// One step of the finger at `point` (ten-thousandths of a screen of
    /// `size` points).
    pub(crate) async fn touch(
        &self,
        serves: &Arc<Serves>,
        axe: &Path,
        device: &DeviceId,
        phase: TouchPhase,
        point: (u16, u16),
        size: (f64, f64),
    ) -> Result<()> {
        let slot = self.device(device);
        let mut held = slot.lock().await;
        held.steps += 1;
        let done = self
            .step(&mut held, serves, axe, device, phase, point, size)
            .await;
        if held.token.is_some() {
            held.at = (point, size);
            self.lift_when_idle(&slot, held.steps, serves, axe, device);
        }
        done
    }

    /// Lifts the held finger if no step comes in [`Self::idle`].
    fn lift_when_idle(
        &self,
        slot: &Arc<tokio::sync::Mutex<Device>>,
        steps: u64,
        serves: &Arc<Serves>,
        axe: &Path,
        device: &DeviceId,
    ) {
        let (slot, serves, axe, device, idle) = (
            slot.clone(),
            serves.clone(),
            PathBuf::from(axe),
            device.clone(),
            self.idle,
        );
        tokio::spawn(async move {
            tokio::time::sleep(idle).await;
            let mut held = slot.lock().await;
            if held.steps != steps {
                return;
            }
            let Some(token) = held.token.take() else {
                return;
            };
            let ((point, size), screen) = (held.at, held.screen.clone().flatten());
            let args = args::touch(&device, true, point, size, Some(&token), screen.as_ref());
            let lifted = serves
                .call(&axe, &device, Lane::Input, &args, SERVE_TIMEOUT)
                .await;
            if lifted.is_err() {
                // Best effort: the serve may be gone with it.
                let _ = lift(&axe, &device, point, size, &token, screen.as_ref()).await;
            }
        });
    }

    #[allow(clippy::too_many_arguments)]
    async fn step(
        &self,
        held: &mut Device,
        serves: &Serves,
        axe: &Path,
        device: &DeviceId,
        phase: TouchPhase,
        point: (u16, u16),
        size: (f64, f64),
    ) -> Result<()> {
        if held.screen.is_none() {
            let shown = serves
                .call(
                    axe,
                    device,
                    Lane::Input,
                    &args::displays(device),
                    SERVE_TIMEOUT,
                )
                .await;
            // Asked again next time when it did not say.
            if let Some(shown) = shown.ok().and_then(|d| screen(&d)) {
                held.screen = Some(Some(shown));
            }
        }
        let screen = held.screen.clone().flatten();
        let send = |up: bool, token: Option<String>| {
            let args = args::touch(device, up, point, size, token.as_deref(), screen.as_ref());
            async move {
                serves
                    .call(axe, device, Lane::Input, &args, SERVE_TIMEOUT)
                    .await
            }
        };
        // AXe stops all input when its view of the screen was not ready at
        // a step (right after a boot); a stop that held nothing is cleared
        // and the step goes again, as a new finger where it was.
        let stopped = |answer: &std::result::Result<Value, Failed>| match answer {
            Err(Failed::Refused(said)) => clear_stale_stop(said, device),
            _ => false,
        };
        match phase {
            TouchPhase::Down => {
                // A finger still down (its up never came) is lifted first.
                if let Some(old) = held.token.take() {
                    let _ = send(true, Some(old)).await;
                }
                let mut answer = send(false, None).await;
                if stopped(&answer) {
                    answer = send(false, None).await;
                    if stopped(&answer) {
                        return Err(not_ready());
                    }
                }
                let token = answer.as_ref().ok().and_then(token);
                match (answer, token) {
                    (Ok(_), Some(token)) => {
                        held.token = Some(token);
                        Ok(())
                    }
                    (answer, _) => Err(failed(answer.err())),
                }
            }
            TouchPhase::Move => {
                let Some(token) = held.token.clone() else {
                    return Err(ProtocolError::new(
                        ErrorCode::Conflict,
                        "no finger is down on the simulator",
                    ));
                };
                let answer = send(false, Some(token.clone())).await;
                if stopped(&answer) {
                    // The old contact is gone: a new one goes on from here.
                    let again = send(false, None).await;
                    if stopped(&again) {
                        held.token = None;
                        return Err(not_ready());
                    }
                    held.token = again.as_ref().ok().and_then(self::token);
                    return match (again, &held.token) {
                        (Ok(_), Some(_)) => Ok(()),
                        (again, _) => Err(failed(again.err())),
                    };
                }
                match answer {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        held.token = None;
                        let lifted = lift(axe, device, point, size, &token, screen.as_ref()).await;
                        Err(failed_held(e, lifted))
                    }
                }
            }
            TouchPhase::Up => {
                let Some(token) = held.token.take() else {
                    return Ok(());
                };
                let answer = send(true, Some(token.clone())).await;
                if stopped(&answer) {
                    return Ok(());
                }
                match answer {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        let lifted = lift(axe, device, point, size, &token, screen.as_ref()).await;
                        Err(failed_held(e, lifted))
                    }
                }
            }
        }
    }
}

/// AXe stopped input twice in a row: the next touch clears it again.
fn not_ready() -> ProtocolError {
    ProtocolError::new(
        ErrorCode::Conflict,
        "the simulator's screen is not ready yet: touch again",
    )
}

/// Clears AXe's input stop named in `said` when it is one Ovra's own touch
/// caused and that held nothing: its record is AXe's (a `.sock.quarantine.json`
/// in `axe-hid-*` of this user's temporary folder), for `device`, because
/// AXe's view of the screen was not ready yet, and AXe says no cleanup was
/// needed. Any other stop stays: it may have left input half done.
pub(crate) fn clear_stale_stop(said: &str, device: &DeviceId) -> bool {
    let Some(path) = said
        .split_once("delete ")
        .and_then(|(_, rest)| rest.split_once(" to allow input again"))
        .map(|(path, _)| Path::new(path).to_path_buf())
    else {
        return false;
    };
    let tmp = std::env::temp_dir()
        .canonicalize()
        .unwrap_or_else(|_| std::env::temp_dir());
    let Ok(real) = path.canonicalize() else {
        return false;
    };
    let ours = real.starts_with(&tmp)
        && real
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("axe-hid-"))
        && real
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.ends_with(".sock.quarantine.json"));
    if !ours || std::fs::metadata(&real).map_or(true, |m| m.len() > 65_536) {
        return false;
    }
    let Some(record) = std::fs::read(&real)
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
    else {
        return false;
    };
    let diagnostic = record["diagnostic"].as_str().unwrap_or("");
    let stale = record["simulatorUDID"].as_str() == Some(device.as_str())
        && record["reason"] == "uncertainInputCleanup"
        && diagnostic.contains("observationUnavailable")
        && diagnostic.contains("staleSources=display")
        && diagnostic
            .ends_with("cleanup: FBSimulatorControl.FBSimulatorHIDCleanupOutcome.notNeeded)");
    stale && std::fs::remove_file(&real).is_ok()
}

/// Lifts a contact whose serve died, with AXe on its own: a contact left
/// down keeps the simulator busy for every later AXe command.
async fn lift(
    axe: &Path,
    device: &DeviceId,
    point: (u16, u16),
    size: (f64, f64),
    token: &str,
    screen: Option<&(u64, String)>,
) -> bool {
    let args = args::touch(device, true, point, size, Some(token), screen);
    run(axe, args, TIMEOUT).await.is_ok()
}

/// A held finger's step failed; `lifted` whether AXe on its own lifted it.
fn failed_held(error: Failed, lifted: bool) -> ProtocolError {
    if lifted {
        return failed(Some(error));
    }
    ProtocolError::new(
        ErrorCode::Internal,
        "the touch may still be held: if taps stop working, stop and start the simulator",
    )
}

fn failed(error: Option<Failed>) -> ProtocolError {
    let message = match error {
        Some(Failed::Refused(said)) => said.chars().take(300).collect::<String>(),
        Some(Failed::Lost) => "AXe did not answer the touch".to_owned(),
        Some(Failed::NotStarted | Failed::Unservable) => {
            "a held touch needs AXe's serve, which did not start".to_owned()
        }
        None => "AXe gave no token for the touch".to_owned(),
    };
    ProtocolError::new(ErrorCode::Internal, message)
}

/// A token or a UUID AXe answered: hex digits and dashes only, starting
/// with a digit, so it stays one word and never reads as an option.
fn plain(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (text.starts_with(|c: char| c.is_ascii_hexdigit())
        && text.len() <= 64
        && text.chars().all(|c| c.is_ascii_hexdigit() || c == '-'))
    .then(|| text.to_owned())
}

pub(crate) fn token(result: &Value) -> Option<String> {
    plain(&result["token"])
}

/// The active screen in `axe displays`' result.
pub(crate) fn screen(result: &Value) -> Option<(u64, String)> {
    let active = &result["activeScreen"];
    Some((active["id"].as_u64()?, plain(&active["uuid"])?))
}

/// The active screen's size in points in `axe displays`' result.
pub(crate) fn points(result: &Value) -> Option<(f64, f64)> {
    let active = &result["activeScreen"];
    let (w, h) = (active["width"].as_f64()?, active["height"].as_f64()?);
    (w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0).then_some((w, h))
}
