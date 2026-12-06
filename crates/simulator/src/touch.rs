//! A finger the person holds on a simulator's screen, moved live: AXe's
//! selected input puts a contact down and answers its token; each move
//! with the token takes 1 to 3 ms in `axe serve` (measured on a Mac,
//! 2026-12-06), so the screen follows the pointer. A contact left down
//! keeps AXe's input broker busy, so a new down, a lost answer and a
//! shutdown always lift the old one.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

use ovra_core::protocol::simulator::{DeviceId, TouchPhase};
use ovra_core::protocol::{ErrorCode, ProtocolError};
use ovra_core::services::Result;
use serde_json::Value;

use crate::serve::{Failed, Lane, Serves};
use crate::{SERVE_TIMEOUT, TIMEOUT, args, run};

#[derive(Debug, Default)]
struct Device {
    /// The held contact's token.
    token: Option<String>,
    /// The active screen's id and UUID, from `axe displays`, asked once.
    screen: Option<Option<(u64, String)>>,
}

/// The held finger of each device; one step at a time per device.
#[derive(Debug, Default)]
pub(crate) struct Touches {
    devices: Mutex<HashMap<DeviceId, Arc<tokio::sync::Mutex<Device>>>>,
}

impl Touches {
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
        serves: &Serves,
        axe: &Path,
        device: &DeviceId,
        phase: TouchPhase,
        point: (u16, u16),
        size: (f64, f64),
    ) -> Result<()> {
        let held = self.device(device);
        let mut held = held.lock().await;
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
            held.screen = Some(shown.ok().and_then(|d| screen(&d)));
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
        match phase {
            TouchPhase::Down => {
                // A finger still down (its up never came) is lifted first.
                if let Some(old) = held.token.take() {
                    let _ = send(true, Some(old)).await;
                }
                let answer = send(false, None).await;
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
                match send(false, Some(token.clone())).await {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        held.token = None;
                        lift(axe, device, point, size, &token, screen.as_ref()).await;
                        Err(failed(Some(e)))
                    }
                }
            }
            TouchPhase::Up => {
                let Some(token) = held.token.take() else {
                    return Ok(());
                };
                match send(true, Some(token.clone())).await {
                    Ok(_) => Ok(()),
                    Err(e) => {
                        lift(axe, device, point, size, &token, screen.as_ref()).await;
                        Err(failed(Some(e)))
                    }
                }
            }
        }
    }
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
) {
    let args = args::touch(device, true, point, size, Some(token), screen);
    // Best effort: it may be lifted already.
    let _ = run(axe, args, TIMEOUT).await;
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

/// A token or a UUID AXe answered: hex digits and dashes only, so it
/// stays one word on any command line.
fn plain(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (!text.is_empty()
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
