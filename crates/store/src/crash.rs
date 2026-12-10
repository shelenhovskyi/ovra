//! Crash report files (`ovra_core::services::CrashReports`) in
//! `<data dir>/crashes`, the newest ten kept: each run's panics and the
//! errors its window reports go into `<run start ms>.txt`, with secrets
//! (`ovra_core::crash`) and the home folder taken out. `running.json`
//! says a run is on: one that finds it left there knows the last run
//! did not quit, and shows that run's report. Two runs in a row that ended
//! so before they [settled](CrashFiles::settled) make the next a safe
//! start. Nothing leaves the computer.

use std::cell::Cell;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ovra_core::protocol::info::CrashReport;
use serde::{Deserialize, Serialize};

const FOLDER: &str = "crashes";
const RUNNING: &str = "running.json";
/// How many report files are kept.
const KEEP: usize = 10;
/// The most a report file grows to, and the most of one that is read.
const MAX_FILE: u64 = 1024 * 1024;
/// How long a run must last before a crash no longer counts as one while
/// opening.
pub const SETTLE: Duration = Duration::from_secs(30);
/// Runs in a row that ended while opening before the next is a safe start.
const SAFE_AFTER: u32 = 2;

thread_local! {
    /// This thread is writing a report: a panic now must not write again
    /// (it would wait for the lock it holds).
    static WRITING: Cell<bool> = const { Cell::new(false) };
}

/// Marks this thread as writing while it holds [`CrashFiles::writing`],
/// unmarked on drop, also when the write unwinds.
struct Writing<'a>(std::sync::MutexGuard<'a, bool>);

impl<'a> Writing<'a> {
    fn lock(files: &'a CrashFiles) -> Self {
        WRITING.set(true);
        Self(files.writing.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Drop for Writing<'_> {
    fn drop(&mut self) {
        WRITING.set(false);
    }
}

/// `running.json`: the run that is on.
#[derive(Debug, Serialize, Deserialize)]
struct Running {
    /// When it started (milliseconds since the epoch); its file's name.
    run: u64,
    /// The runs right before it that ended unexpectedly while opening.
    early: u32,
    /// It lasted [`SETTLE`].
    settled: bool,
}

#[derive(Debug)]
pub struct CrashFiles {
    dir: PathBuf,
    started: SystemTime,
    run: u64,
    early: u32,
    last: Option<CrashReport>,
    /// The home folder as it is written in paths, shown as `~`.
    home: Option<String>,
    /// Held while a report or `running.json` is written; `true` once the
    /// person quit, after which `running.json` is never written again.
    writing: Mutex<bool>,
    /// The most a report file grows to.
    max_file: u64,
}

impl CrashFiles {
    /// Reads how the last run ended and marks this one as on.
    pub fn start(data_dir: &Path) -> std::io::Result<Self> {
        Self::start_at(data_dir, SystemTime::now(), home())
    }

    fn start_at(data_dir: &Path, now: SystemTime, home: Option<String>) -> std::io::Result<Self> {
        let dir = data_dir.join(FOLDER);
        fs::create_dir_all(&dir)?;
        let before = fs::read(dir.join(RUNNING))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Running>(&bytes).ok());
        let (last, early) = match before {
            None => (None, 0),
            Some(before) => (
                read_report(&dir, before.run),
                if before.settled { 0 } else { before.early + 1 },
            ),
        };
        let run = ms(now);
        let files = Self {
            dir,
            started: now,
            run,
            early,
            last,
            home: home.filter(|h| h.len() > 1),
            writing: Mutex::new(false),
            max_file: MAX_FILE,
        };
        files.mark(false)?;
        prune(&files.dir);
        Ok(files)
    }

    /// Writes this run's panics into its report, then lets the panic go
    /// on as before (printed, the thread unwinds).
    pub fn write_panics(self: &Arc<Self>) {
        let files = Arc::clone(self);
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if WRITING.get() {
                before(info);
                return;
            }
            let payload = info.payload();
            let message = payload
                .downcast_ref::<&str>()
                .copied()
                .or_else(|| payload.downcast_ref::<String>().map(String::as_str))
                .unwrap_or("a panic without a message");
            let location = info.location().map(ToString::to_string);
            let thread = std::thread::current();
            let backtrace = std::backtrace::Backtrace::force_capture().to_string();
            files.append(&ovra_core::crash::panic_entry(
                SystemTime::now(),
                thread.name(),
                message,
                location.as_deref(),
                &backtrace,
            ));
            before(info);
        }));
    }

    /// This run lasted [`SETTLE`]: a crash from now on is not one while
    /// opening.
    pub fn settled(&self) {
        if let Err(error) = self.mark(true) {
            eprintln!("ovra: could not mark the run as settled: {error}");
        }
    }

    /// The person quit: the next run finds nothing to report.
    pub fn quit(&self) {
        let mut quit = Writing::lock(self);
        *quit.0 = true;
        let _ = fs::remove_file(self.dir.join(RUNNING));
    }

    fn mark(&self, settled: bool) -> std::io::Result<()> {
        let quit = Writing::lock(self);
        if *quit.0 {
            return Ok(());
        }
        let running = Running {
            run: self.run,
            early: if settled { 0 } else { self.early },
            settled,
        };
        let json = serde_json::to_vec(&running).map_err(std::io::Error::other)?;
        let path = self.dir.join(RUNNING);
        let part = self.dir.join(format!("{RUNNING}.part"));
        fs::write(&part, json)?;
        fs::rename(part, path)
    }

    fn file(&self) -> PathBuf {
        self.dir.join(format!("{}.txt", self.run))
    }

    /// Adds `entry` to this run's report, the home folder shown as `~`;
    /// nothing once the file is [`MAX_FILE`] long. Never panics: it runs
    /// inside the panic hook.
    fn append(&self, entry: &str) {
        let _writing = Writing::lock(self);
        self.write_entry(entry);
    }

    fn write_entry(&self, entry: &str) {
        let path = self.file();
        let size = fs::metadata(&path).map_or(0, |m| m.len());
        if size >= self.max_file {
            return;
        }
        let mut text = String::new();
        if size == 0 {
            text.push_str(&ovra_core::crash::report_head(
                env!("CARGO_PKG_VERSION"),
                self.started,
            ));
        }
        text.push_str(entry);
        if let Some(home) = &self.home {
            text = without_home(&text, home);
        }
        let written = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        if let Err(error) = written {
            eprintln!("ovra: could not write the crash report: {error}");
        }
    }
}

impl ovra_core::services::CrashReports for CrashFiles {
    fn last(&self) -> Option<CrashReport> {
        self.last.clone()
    }

    fn safe_start(&self) -> bool {
        self.early >= SAFE_AFTER
    }

    fn add(&self, entry: &str) {
        self.append(entry);
    }
}

/// `text` with each path under `home` (the folder itself, or followed by
/// a path separator) starting with `~`; `/home/dana` stays when home is
/// `/home/dan`.
fn without_home(text: &str, home: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find(home) {
        let after = &rest[at + home.len()..];
        let before = rest[..at].chars().next_back();
        let starts =
            before.is_none_or(|c| matches!(c, '"' | '\'' | '(' | '=') || c.is_whitespace());
        let ends = after
            .chars()
            .next()
            .is_none_or(|c| matches!(c, '/' | '\\' | '"' | '\'' | ':' | ')') || c.is_whitespace());
        out.push_str(&rest[..at]);
        out.push_str(if starts && ends { "~" } else { home });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn read_report(dir: &Path, run: u64) -> Option<CrashReport> {
    let bytes = fs::read(dir.join(format!("{run}.txt"))).ok()?;
    let end = bytes
        .len()
        .min(usize::try_from(MAX_FILE).unwrap_or(usize::MAX));
    let text = String::from_utf8_lossy(&bytes[..end]).into_owned();
    (!text.trim().is_empty()).then_some(CrashReport { at_ms: run, text })
}

/// Removes all but the newest [`KEEP`] report files.
fn prune(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut runs: Vec<u64> = entries
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.strip_suffix(".txt")?.parse().ok())
        .collect();
    runs.sort_unstable_by(|a, b| b.cmp(a));
    for run in runs.into_iter().skip(KEEP) {
        let _ = fs::remove_file(dir.join(format!("{run}.txt")));
    }
}

fn ms(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

fn home() -> Option<String> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(|home| home.trim_end_matches(['/', '\\']).to_owned())
}

#[cfg(test)]
mod tests;
