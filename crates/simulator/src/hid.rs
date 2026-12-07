//! Touches straight into a running simulator through Xcode's SimulatorKit,
//! the way Simulator.app sends them: a `SimDeviceLegacyHIDClient` per
//! device and `IndigoHIDMessageForMouseNSEvent` messages (the approach of
//! serve-sim, github.com/EvanBacon/serve-sim, Apache-2.0). AXe 2.2.0 made
//! the first input after about a second without input wait 0.3 to 6 s;
//! this path answered every touch in under 1 ms, after any pause, on the
//! owner's Mac (2026-12-07). SimulatorKit is private and can change with
//! Xcode: when it cannot be reached, input goes through AXe as before.
//! Keys and text stay with AXe: Xcode 27 no longer takes keyboard input
//! from this client.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use ovra_core::protocol::simulator::{DeviceId, SCREEN_SPAN, SimInput, TouchPhase};

/// A finger held with no step for this long is lifted: the page that held
/// it went away.
const IDLE: Duration = Duration::from_secs(10);
/// A swipe's moves, spread over [`SWIPE`], so iOS sees a flick.
const SWIPE_MOVES: u16 = 12;
const SWIPE: Duration = Duration::from_millis(240);

/// One touch message: the finger at `x`, `y` (0 to 1 of the screen),
/// `up` or down (a down where the finger already is moves it), sent
/// `after` the step before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Step {
    pub(crate) up: bool,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) after: Duration,
}

fn at(x: u16, y: u16, up: bool, after: Duration) -> Step {
    let span = f64::from(SCREEN_SPAN);
    Step {
        up,
        x: f64::from(x.min(SCREEN_SPAN)) / span,
        y: f64::from(y.min(SCREEN_SPAN)) / span,
        after,
    }
}

/// The touch messages for `input`; `None` for input that is not a touch.
pub(crate) fn steps(input: &SimInput) -> Option<Vec<Step>> {
    let now = Duration::ZERO;
    Some(match *input {
        SimInput::Tap { x, y } => vec![at(x, y, false, now), at(x, y, true, now)],
        SimInput::Touch { phase, x, y } => vec![at(x, y, phase == TouchPhase::Up, now)],
        SimInput::Swipe {
            from_x,
            from_y,
            to_x,
            to_y,
        } => {
            let gap = SWIPE / u32::from(SWIPE_MOVES);
            let mut steps = vec![at(from_x, from_y, false, now)];
            for i in 1..=SWIPE_MOVES {
                let along = |from: u16, to: u16| {
                    let (from, to) = (i32::from(from), i32::from(to));
                    let at = from + (to - from) * i32::from(i) / i32::from(SWIPE_MOVES);
                    u16::try_from(at).unwrap_or(0)
                };
                steps.push(at(along(from_x, to_x), along(from_y, to_y), false, gap));
            }
            steps.push(at(to_x, to_y, true, now));
            steps
        }
        SimInput::Text { .. } | SimInput::Key { .. } | SimInput::Home => return None,
    })
}

/// How sending went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    All,
    /// Nothing reached the device: send it another way.
    Nothing,
    /// The device stopped taking touches part way.
    Part,
}

/// The touch path of every device, with the finger each one holds.
#[derive(Debug)]
pub(crate) struct Hid {
    sender: platform::Sender,
    /// Counts steps per device, so an idle lift knows no step came since.
    held: std::sync::Arc<Mutex<HashMap<DeviceId, u64>>>,
    /// Whether a touch went through here since Ovra started.
    works: AtomicBool,
}

impl Default for Hid {
    fn default() -> Self {
        Self {
            sender: platform::Sender::start(),
            held: std::sync::Arc::default(),
            works: AtomicBool::new(false),
        }
    }
}

impl Hid {
    /// Sends `steps` to `device`, each after its pause.
    pub(crate) async fn send(&self, device: &DeviceId, steps: &[Step]) -> Sent {
        for (i, step) in steps.iter().enumerate() {
            if !step.after.is_zero() {
                tokio::time::sleep(step.after).await;
            }
            if !self.sender.touch(device, *step).await {
                return if i == 0 { Sent::Nothing } else { Sent::Part };
            }
        }
        if let Some(last) = steps.last() {
            self.note(device, *last);
        }
        self.works.store(true, Ordering::Relaxed);
        Sent::All
    }

    /// Whether touches go through here (so AXe's input need not be kept
    /// warm for them).
    pub(crate) fn works(&self) -> bool {
        self.works.load(Ordering::Relaxed)
    }

    /// Lifts a finger left down if no step comes in [`IDLE`].
    fn note(&self, device: &DeviceId, last: Step) {
        let count = {
            let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
            let count = held.entry(device.clone()).or_default();
            *count += 1;
            *count
        };
        if last.up {
            return;
        }
        let (held, sender, device) = (self.held.clone(), self.sender.clone(), device.clone());
        tokio::spawn(async move {
            tokio::time::sleep(IDLE).await;
            let still = held
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&device)
                == Some(&count);
            if still {
                sender.touch(&device, Step { up: true, ..last }).await;
            }
        });
    }

    /// Forgets a device shut down: its client went with its boot.
    pub(crate) fn forget(&self, device: &DeviceId) {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
        self.sender.forget(device);
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    use ovra_core::protocol::simulator::DeviceId;

    use super::Step;

    /// No SimulatorKit off a Mac: nothing is ever sent.
    #[derive(Debug, Clone)]
    pub(super) struct Sender;

    impl Sender {
        pub(super) fn start() -> Self {
            Self
        }

        pub(super) async fn touch(&self, _device: &DeviceId, _step: Step) -> bool {
            false
        }

        pub(super) fn forget(&self, _device: &DeviceId) {}
    }
}

#[cfg(target_os = "macos")]
#[path = "hid_mac.rs"]
mod platform;
