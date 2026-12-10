//! Keeps a shown simulator's input warm. AXe 2.2.0 makes the first input
//! after a pause of about a second wait 0.3 to 6 s (once 14 s), while
//! input that follows input answers in 50 to 120 ms (measured on a Mac,
//! 2026-12-07). So while the Simulator tab asks for frames, a key with no
//! effect in iOS (F24) goes to the device every [`EVERY`]: taps then took
//! 61 to 123 ms instead of up to 6 s. A key every 0.5 s left taps at ~350
//! ms. The key goes through the input serve, between taps: AXe refuses a
//! second serve's input on the same device while one runs ("Another AXe
//! command is using the simulator").

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ovra_services::protocol::simulator::DeviceId;

use crate::SERVE_TIMEOUT;
use crate::serve::{Failed, Lane, Serves};

/// How often the key goes while the tab shows the device.
pub(crate) const EVERY: Duration = Duration::from_millis(200);
/// The keys stop this long after the tab last asked for a frame.
pub(crate) const IDLE: Duration = Duration::from_secs(3);
/// HID usage of F24: no iOS app reads it, and it types nothing.
const KEY: &str = "115";

type Asked = Arc<Mutex<Instant>>;

type Devices = Arc<Mutex<HashMap<DeviceId, Asked>>>;

/// The devices kept warm, each with when the tab last asked for it.
#[derive(Debug)]
pub(crate) struct Warm {
    devices: Devices,
    every: Duration,
    idle: Duration,
}

impl Default for Warm {
    fn default() -> Self {
        Self::with_times(EVERY, IDLE)
    }
}

/// Takes `device` off the map if its entry is still `asked`'s; says whether
/// the loop of `asked` is to go on (it is still `device`'s and was asked
/// for within `idle`).
fn still_asked(
    devices: &Devices,
    device: &DeviceId,
    asked: &Asked,
    idle: Option<Duration>,
) -> bool {
    // Under the map's lock, so a `keep` either finds the loop going or
    // starts a new one.
    let mut map = devices.lock().unwrap_or_else(PoisonError::into_inner);
    if !map.get(device).is_some_and(|a| Arc::ptr_eq(a, asked)) {
        return false;
    }
    let since = asked
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .elapsed();
    if idle.is_some_and(|idle| since < idle) {
        return true;
    }
    map.remove(device);
    false
}

impl Warm {
    pub(crate) fn with_times(every: Duration, idle: Duration) -> Self {
        Self {
            devices: Arc::default(),
            every,
            idle,
        }
    }

    /// Whether the input of `device` is kept warm now.
    #[cfg(all(test, unix))]
    pub(crate) fn keeps(&self, device: &DeviceId) -> bool {
        self.devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains_key(device)
    }

    /// The tab shows `device`: keeps its input warm until [`IDLE`] after
    /// the last such call.
    pub(crate) fn keep(&self, serves: &Arc<Serves>, axe: PathBuf, device: &DeviceId) {
        let asked: Asked = {
            let mut map = self.devices.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(asked) = map.get(device) {
                *asked.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
                return;
            }
            let asked = Arc::new(Mutex::new(Instant::now()));
            map.insert(device.clone(), asked.clone());
            asked
        };
        let (devices, serves, device) = (self.devices.clone(), serves.clone(), device.clone());
        let (every, idle) = (self.every, self.idle);
        tokio::spawn(async move {
            let key = vec![
                "key".to_owned(),
                KEY.to_owned(),
                "--udid".to_owned(),
                device.as_str().to_owned(),
            ];
            while still_asked(&devices, &device, &asked, Some(idle)) {
                let sent = Instant::now();
                match serves
                    .call(&axe, &device, Lane::Input, &key, SERVE_TIMEOUT)
                    .await
                {
                    // No serve: keys from new processes would cost more
                    // than the lag they save. The next frame tries again.
                    Err(Failed::NotStarted | Failed::Unservable) => {
                        still_asked(&devices, &device, &asked, None);
                        return;
                    }
                    Ok(_) | Err(Failed::Refused(_) | Failed::Lost) => {}
                }
                tokio::time::sleep(every.saturating_sub(sent.elapsed())).await;
            }
        });
    }

    /// Stops keeping a device shut down warm.
    pub(crate) fn forget(&self, device: &DeviceId) {
        self.devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
    }
}
