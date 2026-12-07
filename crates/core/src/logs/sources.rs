//! Sources whose lines live elsewhere: a page's console in the browser
//! service, a long run's log file. Each is asked for its new lines right
//! before the log is read.

use std::path::PathBuf;
use std::sync::Mutex;

use super::Pull;
use crate::Core;
use crate::protocol::browser::PageId;
use crate::protocol::logs::LogLevel;

/// Console messages read at once; a page keeps no more than this.
const CONSOLE_BATCH: usize = 500;
/// Bytes of a run's log read at once, and at most in one pull: a run far
/// ahead of its readers is caught up over several.
pub(crate) const RUN_BATCH: usize = 256 * 1024;
pub(crate) const RUN_PULL: usize = 4 * RUN_BATCH;

/// A page's console in an agent's browser.
#[derive(Debug)]
pub(crate) struct Console {
    page: PageId,
    seen: Mutex<u64>,
}

impl Console {
    pub(crate) fn new(page: PageId) -> Self {
        Self {
            page,
            seen: Mutex::new(0),
        }
    }
}

impl Pull for Console {
    fn pull(&self, core: &Core) -> Vec<(Option<LogLevel>, String)> {
        let mut seen = self
            .seen
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Ok(logged) = core
            .browser_state()
            .console(&self.page, *seen, CONSOLE_BATCH)
        else {
            return Vec::new();
        };
        if let Some(last) = logged.last() {
            *seen = last.n;
        }
        logged
            .into_iter()
            .map(|e| {
                let level = match e.level.as_str() {
                    "error" => LogLevel::Error,
                    "warning" => LogLevel::Warning,
                    "debug" => LogLevel::Debug,
                    _ => LogLevel::Info,
                };
                (Some(level), e.text)
            })
            .collect()
    }
}

/// A long run's log file, read as the run writes it, whole lines only.
#[derive(Debug)]
pub(crate) struct RunLog {
    log: PathBuf,
    /// Bytes of the file taken so far; `None` once `until` was seen.
    read: Mutex<Option<u64>>,
    /// A line after which the file holds no more output for people: a
    /// profiled run's profile follows it (`agents::profile::MARKER`).
    until: Option<&'static str>,
}

impl RunLog {
    pub(crate) fn new(log: PathBuf, until: Option<&'static str>) -> Self {
        Self {
            log,
            read: Mutex::new(Some(0)),
            until,
        }
    }
}

impl Pull for RunLog {
    fn pull(&self, core: &Core) -> Vec<(Option<LogLevel>, String)> {
        let mut read = self
            .read
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut out = Vec::new();
        let mut taken = 0;
        while taken < RUN_PULL {
            let Some(at) = *read else { return out };
            let Ok(bytes) = core.long_runs().read_at(&self.log, at, RUN_BATCH) else {
                return out;
            };
            // A line still being written waits for its end; a batch with
            // no line end at all is taken whole, so a long line moves on.
            let whole = match bytes.iter().rposition(|b| *b == b'\n') {
                Some(end) => end + 1,
                // Never inside a character.
                None if bytes.len() == RUN_BATCH => match std::str::from_utf8(&bytes) {
                    // A character split at the end waits for its rest.
                    Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => e.valid_up_to(),
                    _ => bytes.len(),
                },
                None => return out,
            };
            *read = Some(at + whole as u64);
            taken += whole;
            let text = String::from_utf8_lossy(&bytes[..whole]).into_owned();
            if let Some(cut) = self.until.and_then(|until| text.find(until)) {
                *read = None;
                out.push((None, text[..cut].to_owned()));
                return out;
            }
            out.push((None, text));
            if bytes.len() < RUN_BATCH {
                return out;
            }
        }
        out
    }
}
