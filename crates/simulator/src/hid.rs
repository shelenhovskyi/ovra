//! Touches straight into a running simulator through Xcode's SimulatorKit,
//! the way Simulator.app sends them: a `SimDeviceLegacyHIDClient` per
//! device and `IndigoHIDMessageForMouseNSEvent` messages (the approach of
//! serve-sim, github.com/EvanBacon/serve-sim, Apache-2.0). AXe 2.2.0 made
//! the first input after about a second without input wait 0.3 to 6 s;
//! this path answered every touch in under 1 ms, after any pause, on the
//! owner's Mac (2026-12-07). SimulatorKit is private and can change with
//! Xcode: when a device's touches cannot go this way, they go through AXe
//! as before, and this way is not tried for that device for [`RETRY`].
//! Keys and text stay with AXe: Xcode 27 no longer takes keyboard input
//! from this client.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ovra_services::protocol::simulator::{DeviceId, SCREEN_SPAN, SimInput, TouchPhase};
use tokio::time::Instant;

use crate::touch::IDLE;

/// After a device's touches could not go this way, AXe carries them this
/// long before this way is tried again.
pub(crate) const RETRY: Duration = Duration::from_secs(30);
/// How long a tap's finger stays down: iOS can miss a down and up sent
/// together (serve-sim holds 40 ms too).
pub(crate) const TAP_HOLD: Duration = Duration::from_millis(40);
/// Gestures in a row that went through here and left the screen as it
/// was: then the device takes these touches without acting on them (seen
/// 2026-12-08 on a simulator an agent booted: every touch answered ok,
/// the screen never moved) and its touches go through AXe until it boots
/// again.
pub(crate) const QUIET: u8 = 4;
/// How long a gesture's effect may take to show in a frame.
pub(crate) const SETTLE: Duration = Duration::from_secs(1);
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
        SimInput::Tap { x, y } => vec![at(x, y, false, now), at(x, y, true, TAP_HOLD)],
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

/// What became of one touch message.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Touched {
    Took,
    /// It did not reach the device.
    Refused,
    /// No answer in time: it may still land.
    Unknown,
}

/// How sending went.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Sent {
    All,
    /// Nothing reached the device: send it another way.
    Nothing,
    /// The device stopped taking touches part way, or did not say whether
    /// it took one: not sent again another way, as it may still land.
    Part,
}

#[derive(Debug, Default)]
struct Device {
    /// Whether the last touch went through here.
    works: bool,
    /// Not tried until then, after a touch that did not go through.
    skip_until: Option<Instant>,
    /// The step that last went, so an idle lift knows none came since.
    last: u64,
    /// Gestures in a row the screen did not answer.
    quiet: u8,
}

/// The touch path of every device, with the finger each one holds.
#[derive(Debug, Clone)]
pub(crate) struct Hid {
    sender: platform::Sender,
    devices: Arc<Mutex<HashMap<DeviceId, Device>>>,
    /// Numbers every step of every device, across reboots.
    steps: Arc<AtomicU64>,
}

impl Default for Hid {
    fn default() -> Self {
        Self {
            sender: platform::Sender::start(),
            devices: Arc::default(),
            steps: Arc::default(),
        }
    }
}

impl Hid {
    fn device<T>(&self, device: &DeviceId, f: impl FnOnce(&mut Device) -> T) -> T {
        let mut devices = self.devices.lock().unwrap_or_else(PoisonError::into_inner);
        f(devices.entry(device.clone()).or_default())
    }

    /// Sends `steps` to `device`, each after its pause.
    pub(crate) async fn send(&self, device: &DeviceId, steps: &[Step]) -> Sent {
        let skip = self.device(device, |d| {
            d.quiet >= QUIET || d.skip_until.is_some_and(|t| Instant::now() < t)
        });
        if skip {
            return Sent::Nothing;
        }
        let mut last = None;
        for step in steps {
            if !step.after.is_zero() {
                tokio::time::sleep(step.after).await;
            }
            let touched = self.sender.touch(device, *step).await;
            if touched != Touched::Took {
                self.device(device, |d| {
                    d.works = false;
                    d.skip_until = Some(Instant::now() + RETRY);
                });
                // A finger that may be down is lifted when idle.
                let down = if touched == Touched::Unknown {
                    Some(*step)
                } else {
                    last
                };
                return match down {
                    None => Sent::Nothing,
                    Some(down) => {
                        self.note(device, down);
                        Sent::Part
                    }
                };
            }
            last = Some(*step);
        }
        self.device(device, |d| d.works = true);
        if let Some(last) = last {
            self.note(device, last);
        }
        Sent::All
    }

    /// Whether `device`'s touches go through here (so AXe's input need not
    /// be kept warm for them).
    pub(crate) fn works(&self, device: &DeviceId) -> bool {
        self.device(device, |d| d.works && d.quiet < QUIET)
    }

    /// Notes whether the screen changed after a gesture sent here; after
    /// [`QUIET`] in a row that left it as it was, the device's touches go
    /// through AXe until it is forgotten (shut down).
    pub(crate) fn answered(&self, device: &DeviceId, changed: bool) {
        self.device(device, |d| {
            d.quiet = if changed {
                0
            } else {
                d.quiet.saturating_add(1)
            };
        });
    }

    /// Lifts a finger `last` left down if no step comes in [`IDLE`].
    fn note(&self, device: &DeviceId, last: Step) {
        let number = self.steps.fetch_add(1, Ordering::Relaxed) + 1;
        self.device(device, |d| d.last = number);
        if last.up {
            return;
        }
        let (devices, sender, device) = (self.devices.clone(), self.sender.clone(), device.clone());
        tokio::spawn(async move {
            tokio::time::sleep(IDLE).await;
            let still = devices
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&device)
                .is_some_and(|d| d.last == number);
            if still {
                let up = Step {
                    up: true,
                    after: Duration::ZERO,
                    ..last
                };
                sender.touch(&device, up).await;
            }
        });
    }

    /// Forgets a device shut down: its client went with its boot.
    pub(crate) fn forget(&self, device: &DeviceId) {
        self.devices
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
        self.sender.forget(device);
    }
}

/// Answers from a script, for tests: each touch takes the next answer
/// (none left: not sent) and the sent ones are kept.
#[cfg(test)]
mod platform {
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex, PoisonError};

    use ovra_services::protocol::simulator::DeviceId;

    use super::{Step, Touched};

    #[derive(Debug, Clone, Default)]
    pub(crate) struct Sender {
        pub(crate) answers: Arc<Mutex<VecDeque<Touched>>>,
        pub(crate) sent: Arc<Mutex<Vec<Step>>>,
    }

    impl Sender {
        pub(super) fn start() -> Self {
            Self::default()
        }

        pub(super) async fn touch(&self, _device: &DeviceId, step: Step) -> Touched {
            let answer = self
                .answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .unwrap_or(Touched::Refused);
            if answer == Touched::Took {
                self.sent
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(step);
            }
            answer
        }

        pub(super) fn forget(&self, _device: &DeviceId) {}
    }
}

#[cfg(all(not(test), not(target_os = "macos")))]
mod platform {
    use ovra_services::protocol::simulator::DeviceId;

    use super::{Step, Touched};

    /// No SimulatorKit off a Mac: nothing is ever sent.
    #[derive(Debug, Clone)]
    pub(super) struct Sender;

    impl Sender {
        pub(super) fn start() -> Self {
            Self
        }

        pub(super) async fn touch(&self, _device: &DeviceId, _step: Step) -> Touched {
            Touched::Refused
        }

        pub(super) fn forget(&self, _device: &DeviceId) {}
    }
}

#[cfg(all(not(test), target_os = "macos"))]
#[path = "hid_mac.rs"]
mod platform;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use ovra_services::protocol::simulator::DeviceId;

    use super::{Hid, IDLE, QUIET, RETRY, Sent, Step, Touched};

    const OK: bool = true;

    fn phone() -> DeviceId {
        DeviceId::parse("A1B2C3D4-0000-4000-8000-000000000001").unwrap_or_else(|e| panic!("{e}"))
    }

    fn step(up: bool) -> Step {
        Step {
            up,
            x: 0.5,
            y: 0.5,
            after: Duration::ZERO,
        }
    }

    fn answer(hid: &Hid, answers: &[bool]) {
        let answers = answers.iter().map(|&took| {
            if took {
                Touched::Took
            } else {
                Touched::Refused
            }
        });
        hid.sender
            .answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend(answers);
    }

    fn sent(hid: &Hid) -> Vec<bool> {
        let sent = hid
            .sender
            .sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        sent.iter().map(|s| s.up).collect()
    }

    async fn settle() {
        for _ in 0..5 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_takes_nothing_goes_to_axe_for_a_while() {
        let hid = Hid::default();
        assert_eq!(hid.send(&phone(), &[step(false)]).await, Sent::Nothing);
        assert!(!hid.works(&phone()));
        // Not even tried meanwhile: the answer waiting stays.
        answer(&hid, &[true]);
        assert_eq!(hid.send(&phone(), &[step(true)]).await, Sent::Nothing);
        tokio::time::sleep(RETRY).await;
        assert_eq!(hid.send(&phone(), &[step(true)]).await, Sent::All);
        assert!(hid.works(&phone()));
    }

    #[tokio::test(start_paused = true)]
    async fn a_finger_left_down_is_lifted_unless_a_step_comes() {
        let hid = Hid::default();
        answer(&hid, &[true, true, true]);
        assert_eq!(hid.send(&phone(), &[step(false)]).await, Sent::All);
        tokio::time::sleep(IDLE / 2).await;
        assert_eq!(hid.send(&phone(), &[step(false)]).await, Sent::All);
        tokio::time::sleep(IDLE / 2 + Duration::from_millis(1)).await;
        settle().await;
        assert_eq!(
            sent(&hid),
            [false, false],
            "the second step put off the lift"
        );
        tokio::time::sleep(IDLE / 2).await;
        settle().await;
        assert_eq!(sent(&hid), [false, false, true]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_that_stops_part_way_has_its_finger_lifted() {
        let hid = Hid::default();
        answer(&hid, &[true, false]);
        assert_eq!(
            hid.send(&phone(), &[step(false), step(false)]).await,
            Sent::Part
        );
        assert!(!hid.works(&phone()));
        answer(&hid, &[true]);
        tokio::time::sleep(IDLE + Duration::from_millis(1)).await;
        settle().await;
        assert_eq!(sent(&hid), [false, true]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_touch_with_no_answer_is_not_sent_again_and_is_lifted() {
        let hid = Hid::default();
        hid.sender
            .answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push_back(Touched::Unknown);
        // Part: the caller must not send it through AXe as well.
        assert_eq!(
            hid.send(&phone(), &[step(false), step(true)]).await,
            Sent::Part
        );
        answer(&hid, &[OK]);
        tokio::time::sleep(IDLE + Duration::from_millis(1)).await;
        settle().await;
        assert_eq!(sent(&hid), [true]);
    }

    #[tokio::test(start_paused = true)]
    async fn a_device_whose_screen_never_answers_goes_to_axe() {
        let hid = Hid::default();
        answer(&hid, &[OK, OK, OK]);
        for _ in 0..QUIET - 1 {
            hid.answered(&phone(), false);
        }
        hid.answered(&phone(), true);
        assert_eq!(hid.send(&phone(), &[step(true)]).await, Sent::All);
        for _ in 0..QUIET {
            hid.answered(&phone(), false);
        }
        assert!(!hid.works(&phone()));
        assert_eq!(hid.send(&phone(), &[step(true)]).await, Sent::Nothing);
        hid.forget(&phone());
        assert_eq!(hid.send(&phone(), &[step(true)]).await, Sent::All);
    }
}
