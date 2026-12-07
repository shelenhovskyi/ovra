//! `axe serve`: one AXe process per running simulator, kept between calls,
//! so a frame or an input starts no process. Measured on a Mac
//! (2026-12-06): a screenshot ~30 ms against ~400 ms through simctl, a key
//! ~90 ms against ~130 ms for a new AXe.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use ovra_core::protocol::simulator::DeviceId;
use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader, Lines};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};

/// How long a new serve may take to say it is ready.
const READY_TIMEOUT: Duration = Duration::from_secs(5);
/// After a serve did not start, the device goes without one this long
/// instead of starting one for every frame.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Why a call did not go through serve.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Failed {
    /// The command cannot be written as a serve line: run it on its own.
    Unservable,
    /// No serve runs for the device: run it on its own.
    NotStarted,
    /// The line went to serve but no answer came (it hung or died): it may
    /// have run, so input must not run again on its own.
    Lost,
    /// AXe answered with an error, in its words.
    Refused(String),
}

#[derive(Debug)]
struct Process {
    // Held so the process is killed when this is dropped.
    _child: Child,
    stdin: ChildStdin,
    out: Lines<BufReader<ChildStdout>>,
}

#[derive(Debug, Default)]
struct Slot {
    process: Option<Process>,
    /// When a serve last failed to start.
    failed: Option<Instant>,
}

type Shared = Arc<tokio::sync::Mutex<Slot>>;

/// Which of a device's two serve processes a call goes to: frames apart
/// from input, so a finger's move never waits behind a screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Lane {
    Input,
    Frames,
    /// The key that keeps input warm (`warm.rs`).
    Warm,
}

/// The serve processes, one per device, each used by one call at a time.
#[derive(Debug, Default)]
pub(crate) struct Serves {
    slots: Mutex<HashMap<(DeviceId, Lane), Shared>>,
}

impl Serves {
    /// Runs `args`, an AXe command for `device` as the command line has it
    /// (with `--udid`), through `axe`'s serve process for the device,
    /// started on first use; answers the result of AXe's JSON.
    pub(crate) async fn call(
        &self,
        axe: &Path,
        device: &DeviceId,
        lane: Lane,
        args: &[String],
        timeout: Duration,
    ) -> Result<Value, Failed> {
        let line = line(args, device).ok_or(Failed::Unservable)?;
        let slot = self
            .slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .entry((device.clone(), lane))
            .or_default()
            .clone();
        let mut slot = slot.lock().await;
        if slot.process.is_none() {
            if slot.failed.is_some_and(|at| at.elapsed() < RETRY_AFTER) {
                return Err(Failed::NotStarted);
            }
            slot.process = start(axe, device).await;
            if slot.process.is_none() {
                slot.failed = Some(Instant::now());
                return Err(Failed::NotStarted);
            }
        }
        let running = slot.process.as_mut().ok_or(Failed::NotStarted)?;
        let answer = tokio::time::timeout(timeout, ask(running, &line)).await;
        let answer = match answer {
            Ok(Some(answer)) => result(&answer),
            _ => Err(Failed::Lost),
        };
        if answer == Err(Failed::Lost) {
            // Killed, so no late answer is read as the next call's: the
            // next call starts a new one.
            slot.process = None;
        }
        answer
    }

    /// Stops the device's serve processes, if any.
    pub(crate) fn forget(&self, device: &DeviceId) {
        self.slots
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|(d, _), _| d != device);
    }
}

async fn start(axe: &Path, device: &DeviceId) -> Option<Process> {
    let path: OsString = ovra_core::child_path::absolute(std::env::var_os("PATH"));
    let mut child = Command::new(axe)
        .args(["serve", "--udid", device.as_str()])
        .env("PATH", path)
        .current_dir(std::env::temp_dir())
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let stdin = child.stdin.take()?;
    let mut out = BufReader::new(child.stdout.take()?).lines();
    let ready = tokio::time::timeout(READY_TIMEOUT, out.next_line())
        .await
        .ok()?
        .ok()??;
    let ready: Value = serde_json::from_str(&ready).ok()?;
    (ready["data"]["result"]["ready"] == true).then_some(Process {
        _child: child,
        stdin,
        out,
    })
}

async fn ask(process: &mut Process, line: &str) -> Option<String> {
    process.stdin.write_all(line.as_bytes()).await.ok()?;
    process.stdin.write_all(b"\n").await.ok()?;
    process.stdin.flush().await.ok()?;
    process.out.next_line().await.ok()?
}

/// The result of one answer line, or AXe's error.
fn result(answer: &str) -> Result<Value, Failed> {
    let answer: Value = serde_json::from_str(answer).map_err(|_| Failed::Lost)?;
    if answer["didError"] == false {
        return Ok(answer["data"]["result"].clone());
    }
    let message = answer["error"]["message"]
        .as_str()
        .unwrap_or("AXe failed")
        .to_owned();
    Err(Failed::Refused(message))
}

/// `args` as a serve line: without `--udid <device>`, a word other than
/// letters, digits and `.,_-` in single quotes, as a shell reads them.
/// `None` for a word with a quote, a backslash or a line break, which a
/// reader could take otherwise, and for a line naming another `--udid`.
pub(crate) fn line(args: &[String], device: &DeviceId) -> Option<String> {
    let mut words = Vec::with_capacity(args.len());
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--udid" && args.get(i + 1).map(String::as_str) == Some(device.as_str()) {
            i += 2;
            continue;
        }
        let word = &args[i];
        if word.contains(['\'', '"', '\\', '\n', '\r', '\0']) || word == "--udid" {
            return None;
        }
        let plain = !word.is_empty()
            && word
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | ',' | '_' | '-'));
        words.push(if plain {
            word.clone()
        } else {
            format!("'{word}'")
        });
        i += 1;
    }
    Some(words.join(" "))
}
