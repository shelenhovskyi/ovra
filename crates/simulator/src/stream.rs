//! `axe stream-video`: the Simulator tab's frames, pushed by AXe as JPEGs
//! while the tab asks for them, instead of one PNG screenshot per frame.
//!
//! A screenshot of a phone's whole screen is a 1-3 MB PNG; asked for one
//! after another and sent to the page as base64, it kept the page's main
//! thread decoding and the screen a frame or two behind each tap. A
//! stream sends a JPEG (a fifth of that) as soon as the screen changes,
//! and the tab takes the latest when it is ready for one, so no frame
//! waits in a queue. Where the screen can be read straight from
//! SimulatorKit (`fb.rs`) that comes first: AXe sent 10-12 new frames a
//! second during a swipe, that path 54-71.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine as _;
use ovra_services::protocol::simulator::{DeviceId, SimFrame, SimImage};
use tokio::io::AsyncReadExt as _;
use tokio::process::{Child, ChildStdout, Command};
use tokio::sync::watch;
use tokio::time::Instant;

use crate::fb;

/// The most frames a second AXe is asked for (an upper limit to it).
pub(crate) const FPS: &str = "30";
/// A stream no frame was asked of for this long stops: the tab closed or
/// the window hides.
const IDLE: Duration = Duration::from_secs(3);
/// How long a call waits for a frame newer than the one the tab has; a
/// still screen sends none, so the call then answers the same frame.
const WAIT: Duration = Duration::from_secs(1);
/// How long a new stream may take to send its first frame before the call
/// answers without one (the caller then takes a screenshot instead).
const FIRST: Duration = Duration::from_secs(2);
/// After a stream ended without a frame, the device goes without one this
/// long instead of starting one for every frame.
const RETRY_AFTER: Duration = Duration::from_secs(30);
/// AXe sends frames also while nothing moves; a stream that sent none for
/// this long hangs and is ended (the next ask starts a new one).
const SILENT: Duration = Duration::from_secs(5);
/// A bigger frame is not a frame: the stream is read no further.
const MAX_FRAME: usize = 16 << 20;

/// A frame as the tab gets it.
#[derive(Debug)]
struct Frame {
    image: String,
    width: u32,
    height: u32,
    seq: u64,
}

#[derive(Debug)]
struct Stream {
    latest: watch::Sender<Option<Arc<Frame>>>,
    /// When a frame was last asked for.
    asked: Mutex<Instant>,
    /// When it started.
    started: Instant,
    /// When AXe last sent a frame, the same picture again included.
    heard: Mutex<Instant>,
    /// Set when its process (or grab) ended or is to end.
    ended: Arc<AtomicBool>,
    /// Read straight from SimulatorKit rather than from AXe.
    direct: bool,
}

#[derive(Debug, Default)]
struct Slot {
    stream: Option<Arc<Stream>>,
    /// When a stream last ended without sending a frame.
    failed: Option<Instant>,
    /// When a grab straight from SimulatorKit last ended without a frame:
    /// AXe streams the device for [`RETRY_AFTER`] (or until it is
    /// forgotten).
    direct_failed: Option<Instant>,
}

/// One stream per device, started by the first frame asked for.
#[derive(Debug)]
pub(crate) struct Streams {
    slots: Mutex<HashMap<DeviceId, Slot>>,
    /// A stream silent this long is ended ([`SILENT`]).
    silent: Duration,
    grabber: fb::Grabber,
}

impl Default for Streams {
    fn default() -> Self {
        Self::with_silent(SILENT)
    }
}

impl Streams {
    pub(crate) fn with_silent(silent: Duration) -> Self {
        Self {
            slots: Mutex::default(),
            silent,
            grabber: fb::Grabber::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn grabber(&self) -> &fb::Grabber {
        &self.grabber
    }

    /// A frame of `device` newer than `after`, straight from SimulatorKit
    /// or from `axe`'s stream, waiting up to [`WAIT`] for one; the latest
    /// again when none came. `None` when there is no stream or it has sent
    /// nothing yet.
    pub(crate) async fn frame(
        &self,
        axe: Option<&Path>,
        device: &DeviceId,
        after: u64,
    ) -> Option<SimFrame> {
        let stream = self.stream(axe, device)?;
        *stream.asked.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        let mut latest = stream.latest.subscribe();
        // Before the first frame, only until FIRST after the start: a call
        // after that answers at once and the caller takes a screenshot.
        let deadline = if latest.borrow().is_none() {
            stream.started + FIRST
        } else {
            Instant::now() + WAIT
        };
        loop {
            let newer = latest
                .borrow_and_update()
                .as_ref()
                .filter(|f| f.seq > after)
                .cloned();
            if let Some(frame) = newer {
                return Some(shown(&frame));
            }
            if stream.ended.load(Ordering::Relaxed) {
                return latest.borrow().as_ref().map(|f| shown(f));
            }
            let changed = tokio::time::timeout_at(deadline, latest.changed()).await;
            if !matches!(changed, Ok(Ok(()))) {
                return latest.borrow().as_ref().map(|f| shown(f));
            }
        }
    }

    /// The device's running stream's frames, to watch for a newer one;
    /// `None` without a stream that has sent one.
    pub(crate) fn frames(&self, device: &DeviceId) -> Option<Seen> {
        let slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        let stream = slots.get(device)?.stream.as_ref()?;
        if stream.ended.load(Ordering::Relaxed) {
            return None;
        }
        let seq = stream.latest.borrow().as_ref()?.seq;
        Some(Seen {
            frames: stream.latest.subscribe(),
            seq,
        })
    }

    /// Stops the device's stream, if any.
    pub(crate) fn forget(&self, device: &DeviceId) {
        let gone = self
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
        if let Some(stream) = gone.and_then(|s| s.stream) {
            stream.ended.store(true, Ordering::Relaxed);
        }
    }

    /// The device's running stream, started when there is none.
    fn stream(&self, axe: Option<&Path>, device: &DeviceId) -> Option<Arc<Stream>> {
        let mut slots = self.slots.lock().unwrap_or_else(PoisonError::into_inner);
        let slot = slots.entry(device.clone()).or_default();
        if let Some(stream) = &slot.stream {
            if !stream.ended.load(Ordering::Relaxed) {
                return Some(stream.clone());
            }
            if stream.latest.borrow().is_none() {
                if stream.direct {
                    slot.direct_failed = Some(Instant::now());
                } else {
                    slot.failed = Some(Instant::now());
                }
            }
            slot.stream = None;
        }
        let direct_failed = slot
            .direct_failed
            .is_some_and(|at| at.elapsed() < RETRY_AFTER);
        if !direct_failed && let Some(grab) = self.grabber.start(device) {
            let stream = start_direct(grab);
            slot.stream = Some(stream.clone());
            return Some(stream);
        }
        if slot.failed.is_some_and(|at| at.elapsed() < RETRY_AFTER) {
            return None;
        }
        let stream = start(axe?, device, self.silent)?;
        slot.stream = Some(stream.clone());
        Some(stream)
    }
}

/// A stream's frames as they were at one moment.
#[derive(Debug)]
pub(crate) struct Seen {
    frames: watch::Receiver<Option<Arc<Frame>>>,
    seq: u64,
}

impl Seen {
    /// Whether a frame newer than the one seen came within `within`.
    pub(crate) async fn changed(mut self, within: Duration) -> bool {
        let seq = self.seq;
        let newer = self
            .frames
            .wait_for(|f| f.as_ref().is_some_and(|f| f.seq > seq));
        matches!(tokio::time::timeout(within, newer).await, Ok(Ok(_)))
    }
}

fn shown(frame: &Frame) -> SimFrame {
    SimFrame {
        image: frame.image.clone(),
        mime: SimImage::Jpeg,
        width: frame.width,
        height: frame.height,
        seq: frame.seq,
    }
}

/// Starts `axe stream-video` for `device` and the tasks that read it and
/// stop it once no frame is asked for.
fn start(axe: &Path, device: &DeviceId, silent: Duration) -> Option<Arc<Stream>> {
    let path: OsString = ovra_services::child_path::absolute(std::env::var_os("PATH"));
    let mut child = Command::new(axe)
        .args(args(device))
        .env("PATH", path)
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let out = child.stdout.take()?;
    let stream = Arc::new(Stream {
        latest: watch::Sender::new(None),
        asked: Mutex::new(Instant::now()),
        started: Instant::now(),
        heard: Mutex::new(Instant::now()),
        ended: Arc::new(AtomicBool::new(false)),
        direct: false,
    });
    tokio::spawn(read(out, stream.clone()));
    tokio::spawn(watch_idle(child, stream.clone(), silent));
    Some(stream)
}

/// The command line: frames as a 4-byte big-endian length, then a JPEG.
pub(crate) fn args(device: &DeviceId) -> Vec<String> {
    [
        "stream-video",
        "--udid",
        device.as_str(),
        "--format",
        "raw",
        "--fps",
        FPS,
    ]
    .map(String::from)
    .to_vec()
}

/// A stream from a grab straight from SimulatorKit; its `stop` is the
/// stream's end, so forgetting the stream ends the grab.
fn start_direct(grab: fb::Grab) -> Arc<Stream> {
    let stream = Arc::new(Stream {
        latest: watch::Sender::new(None),
        asked: Mutex::new(Instant::now()),
        started: Instant::now(),
        heard: Mutex::new(Instant::now()),
        ended: grab.stop,
        direct: true,
    });
    tokio::spawn(take(grab.jpegs, stream.clone()));
    tokio::spawn(watch_direct(stream.clone()));
    stream
}

/// Takes a grab's frames until it ends.
async fn take(mut jpegs: fb::Jpegs, stream: Arc<Stream>) {
    let mut seq = 0;
    while jpegs.changed().await.is_ok() {
        let jpeg = jpegs.borrow_and_update().clone();
        if let Some(jpeg) = jpeg {
            publish(&stream, &mut seq, &jpeg);
        }
    }
    stream.ended.store(true, Ordering::Relaxed);
    // Wakes the calls waiting for a frame: none comes.
    stream.latest.send_modify(|_| ());
}

/// Ends a grab once no frame is asked for (a still screen sends none, so
/// it is never silent).
async fn watch_direct(stream: Arc<Stream>) {
    while !stream.ended.load(Ordering::Relaxed) {
        tokio::time::sleep(Duration::from_millis(500)).await;
        let idle = stream
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
            >= IDLE;
        if idle {
            stream.ended.store(true, Ordering::Relaxed);
        }
    }
}

/// Hands `jpeg` to the calls waiting for a frame as the next one; one
/// whose size does not read is skipped.
fn publish(stream: &Stream, seq: &mut u64, jpeg: &[u8]) {
    let Some((width, height)) = jpeg_size(jpeg) else {
        return;
    };
    *seq += 1;
    stream.latest.send_replace(Some(Arc::new(Frame {
        image: base64::engine::general_purpose::STANDARD.encode(jpeg),
        width,
        height,
        seq: *seq,
    })));
}

/// Reads frames until the stream ends or one does not read as a frame.
async fn read(mut out: ChildStdout, stream: Arc<Stream>) {
    let mut seq = 0;
    // AXe sends ~17 frames a second on a Mac also while nothing moves
    // (measured 2026-12-07): the same picture again is not a new frame.
    let mut last: Vec<u8> = Vec::new();
    loop {
        let mut size = [0u8; 4];
        if out.read_exact(&mut size).await.is_err() {
            break;
        }
        let size = u32::from_be_bytes(size) as usize;
        if size > MAX_FRAME {
            break;
        }
        let mut jpeg = vec![0; size];
        if out.read_exact(&mut jpeg).await.is_err() {
            break;
        }
        *stream.heard.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        if jpeg == last {
            continue;
        }
        publish(&stream, &mut seq, &jpeg);
        last = jpeg;
    }
    stream.ended.store(true, Ordering::Relaxed);
    // Wakes the calls waiting for a frame: none comes.
    stream.latest.send_modify(|_| ());
}

/// Ends the process once frames are no longer asked for, the stream was
/// forgotten, it ended by itself or it hangs (nothing for [`SILENT`]).
async fn watch_idle(mut child: Child, stream: Arc<Stream>, silent: Duration) {
    loop {
        tokio::select! {
            _ = child.wait() => break,
            () = tokio::time::sleep(Duration::from_millis(500).min(silent)) => {}
        }
        let idle = stream
            .asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
            >= IDLE;
        let silent = stream
            .heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
            >= silent;
        if idle || silent || stream.ended.load(Ordering::Relaxed) {
            break;
        }
    }
    stream.ended.store(true, Ordering::Relaxed);
    // Ended or ending: nothing to report.
    let _ = child.start_kill();
    let _ = child.wait().await;
}

/// A JPEG's width and height, from its start-of-frame segment.
pub(crate) fn jpeg_size(jpeg: &[u8]) -> Option<(u32, u32)> {
    if !jpeg.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    let mut at = 2;
    while at + 4 <= jpeg.len() {
        if jpeg[at] != 0xFF {
            return None;
        }
        let marker = jpeg[at + 1];
        // Fill bytes before a marker.
        if marker == 0xFF {
            at += 1;
            continue;
        }
        let length = usize::from(u16::from_be_bytes([jpeg[at + 2], jpeg[at + 3]]));
        let start_of_frame = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if start_of_frame {
            let segment = jpeg.get(at + 4..at + 9)?;
            let height = u16::from_be_bytes([segment[1], segment[2]]);
            let width = u16::from_be_bytes([segment[3], segment[4]]);
            return (width > 0 && height > 0).then_some((u32::from(width), u32::from(height)));
        }
        if length < 2 {
            return None;
        }
        at += 2 + length;
    }
    None
}
