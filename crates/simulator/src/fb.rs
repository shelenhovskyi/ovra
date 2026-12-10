//! The Simulator tab's frames straight from the simulator's screen: the
//! surface Simulator.app draws, read through SimulatorKit whenever it
//! changes (`fb_mac.rs`), halved and sent as a JPEG. AXe's `stream-video`
//! gave 10-12 new frames a second during a swipe on a Mac (2026-12-08);
//! this path gave 54-71, each a third of the size. Off a Mac, or where
//! SimulatorKit has no such surface, there is none and AXe streams.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

#[cfg(any(test, target_os = "macos"))]
use jpeg_encoder::{ColorType, Encoder};
use ovra_services::protocol::simulator::DeviceId;
use tokio::sync::watch;

#[cfg(any(test, target_os = "macos"))]
/// JPEG quality: text on the screen stays sharp at half size.
const QUALITY: u8 = 70;

/// The latest JPEG of a device's screen; the sender's end is the end of
/// the frames.
pub(crate) type Jpegs = watch::Receiver<Option<Arc<Vec<u8>>>>;
/// The grab's end of [`Jpegs`].
#[cfg(any(test, target_os = "macos"))]
pub(crate) type Latest = watch::Sender<Option<Arc<Vec<u8>>>>;

/// A running grab of one device's screen.
#[derive(Debug)]
pub(crate) struct Grab {
    pub(crate) jpegs: Jpegs,
    /// Set to end it.
    pub(crate) stop: Arc<AtomicBool>,
}

/// Starts grabs of devices' screens.
#[derive(Debug, Clone, Default)]
pub(crate) struct Grabber {
    #[cfg(test)]
    fake: fake::Fake,
}

impl Grabber {
    /// A grab of `device`'s screen; `None` when it cannot be read here.
    pub(crate) fn start(&self, device: &DeviceId) -> Option<Grab> {
        #[cfg(test)]
        return self.fake.start(device);
        #[cfg(all(not(test), target_os = "macos"))]
        return platform::start(device);
        #[cfg(all(not(test), not(target_os = "macos")))]
        {
            let _ = device;
            None
        }
    }

    #[cfg(test)]
    pub(crate) fn fake(&self) -> &fake::Fake {
        &self.fake
    }
}

#[cfg(any(test, target_os = "macos"))]
/// `width` x `height` BGRA pixels, `row` bytes a row, at half the size as
/// RGB (each pixel the mean of four); `None` for a size that does not fit.
pub(crate) fn half_rgb(
    bgra: &[u8],
    width: usize,
    height: usize,
    row: usize,
) -> Option<(Vec<u8>, u16, u16)> {
    let (w, h) = (width / 2, height / 2);
    if w == 0 || h == 0 {
        return None;
    }
    let line = width.checked_mul(4)?;
    let fits = row >= line && bgra.len() >= row.checked_mul(height - 1)?.checked_add(line)?;
    if !fits {
        return None;
    }
    let (w16, h16) = (u16::try_from(w).ok()?, u16::try_from(h).ok()?);
    let mut rgb = Vec::with_capacity(w * h * 3);
    for y in 0..h {
        let top = &bgra[2 * y * row..];
        let below = &bgra[(2 * y + 1) * row..];
        for x in 0..w {
            let at = 8 * x;
            // BGRA in, RGB out.
            for c in [2, 1, 0] {
                let sum = u16::from(top[at + c])
                    + u16::from(top[at + 4 + c])
                    + u16::from(below[at + c])
                    + u16::from(below[at + 4 + c]);
                rgb.push(u8::try_from((sum + 2) / 4).unwrap_or(u8::MAX));
            }
        }
    }
    Some((rgb, w16, h16))
}

#[cfg(any(test, target_os = "macos"))]
/// `rgb` (`width` x `height`) as a JPEG.
pub(crate) fn jpeg(rgb: &[u8], width: u16, height: u16) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    Encoder::new(&mut out, QUALITY)
        .encode(rgb, width, height, ColorType::Rgb)
        .ok()?;
    Some(out)
}

#[cfg(all(not(test), target_os = "macos"))]
#[path = "fb_mac.rs"]
mod platform;

#[cfg(test)]
pub(crate) mod fake {
    use std::collections::VecDeque;
    use std::sync::atomic::AtomicBool;
    use std::sync::{Arc, Mutex, PoisonError};

    use ovra_services::protocol::simulator::DeviceId;
    use tokio::sync::watch;

    use super::{Grab, Latest};

    /// What the next grabs do, in turn; none left: no grab.
    #[derive(Debug, Clone, Default)]
    pub(crate) struct Fake {
        next: Arc<Mutex<VecDeque<Option<Vec<u8>>>>>,
        /// The running grabs' senders, to send more.
        running: Arc<Mutex<Vec<Latest>>>,
        pub(crate) started: Arc<Mutex<Vec<DeviceId>>>,
        /// Each grab's stop flag, in the order they started.
        pub(crate) stops: Arc<Mutex<Vec<Arc<AtomicBool>>>>,
    }

    impl Fake {
        /// A grab that sends `jpeg` and keeps going, or (`None`) one that
        /// ends without a frame.
        pub(crate) fn then(&self, jpeg: Option<Vec<u8>>) {
            lock(&self.next).push_back(jpeg);
        }

        /// The latest running grab sends `jpeg`.
        pub(crate) fn send(&self, jpeg: Vec<u8>) {
            if let Some(sender) = lock(&self.running).last() {
                sender.send_replace(Some(Arc::new(jpeg)));
            }
        }

        /// The running grabs end, as a device that went down.
        pub(crate) fn end(&self) {
            lock(&self.running).clear();
        }

        pub(super) fn start(&self, device: &DeviceId) -> Option<Grab> {
            let next = lock(&self.next).pop_front()?;
            lock(&self.started).push(device.clone());
            let (sender, jpegs) = watch::channel(None);
            if let Some(jpeg) = next {
                sender.send_replace(Some(Arc::new(jpeg)));
                lock(&self.running).push(sender);
            }
            let stop = Arc::new(AtomicBool::new(false));
            lock(&self.stops).push(stop.clone());
            Some(Grab { jpegs, stop })
        }
    }

    fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
        m.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
