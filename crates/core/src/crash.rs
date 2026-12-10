//! Crash reports and safe start (`docs/guide/window.md`, "If Ovra quit
//! unexpectedly"): the window asks how Ovra's last run ended (`info.crash`) and shows one line
//! with Copy report; errors its page does not catch go into this run's
//! report (`info.window_error`). The files are the [`CrashReports`]
//! service's; [`panic_entry`] is what its panic hook writes. Secrets are
//! taken out by the same code as the activity log's. Nothing leaves the
//! computer.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::SystemTime;

use crate::Core;
use crate::protocol::info::{CrashState, InfoRequest, InfoResponse};
use crate::protocol::projects::{ProjectId, ProjectState};
use crate::protocol::{OkResponse, ProtocolError, Response};
use crate::services::CrashReports;

/// The most window errors one run adds: a page that throws in a loop
/// must not fill the disk.
const MAX_WINDOW_ERRORS: usize = 20;
/// The most of one window error's text that is kept, in bytes.
const MAX_WINDOW_ERROR: usize = 4 * 1024;

#[derive(Debug, Default)]
pub(crate) struct State {
    service: Option<Arc<dyn CrashReports>>,
    /// The person closed the line in this run.
    dismissed: AtomicBool,
    window_errors: AtomicUsize,
    /// Projects whose tabs the window wrote in this run.
    tabs_written: Mutex<BTreeSet<ProjectId>>,
}

impl State {
    pub(crate) fn new(service: Option<Arc<dyn CrashReports>>) -> Self {
        Self {
            service,
            ..Self::default()
        }
    }

    fn safe_start(&self) -> bool {
        self.service.as_ref().is_some_and(|s| s.safe_start())
    }
}

/// `info.crash`, `info.dismiss_crash` and `info.window_error`.
pub(crate) fn handle(core: &Core, request: InfoRequest) -> Result<Response, ProtocolError> {
    let state = core.crash();
    match request {
        InfoRequest::DismissCrash => state.dismissed.store(true, Ordering::Relaxed),
        InfoRequest::WindowError { text } => {
            if let Some(service) = &state.service
                && state.window_errors.fetch_add(1, Ordering::Relaxed) < MAX_WINDOW_ERRORS
            {
                service.add(&window_entry(SystemTime::now(), &text));
            }
        }
        _ => {
            let report = match (&state.service, state.dismissed.load(Ordering::Relaxed)) {
                (Some(service), false) => service.last(),
                _ => None,
            };
            return Ok(Response::Info(InfoResponse::Crash(CrashState {
                report,
                safe_start: state.safe_start(),
            })));
        }
    }
    Ok(Response::Ok(OkResponse::Ok))
}

/// `state` as `projects.get_state` answers it: on a safe start the
/// editor tabs are left out (the tree's open folders stay) until the
/// window writes the project's tabs itself, so it opens without what may
/// have crashed it, whichever panel asks first.
pub(crate) fn tabs_on_start(core: &Core, id: &ProjectId, state: ProjectState) -> ProjectState {
    let crash = core.crash();
    if !crash.safe_start()
        || crash
            .tabs_written
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(id)
    {
        return state;
    }
    ProjectState {
        expanded_dirs: state.expanded_dirs,
        ..ProjectState::default()
    }
}

/// The window wrote `id`'s tabs (`projects.set_state` with `open_files`):
/// from now on they are what it chose in this run.
pub(crate) fn tabs_written(core: &Core, id: &ProjectId) {
    core.crash()
        .tabs_written
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(id.clone());
}

/// One panic as a crash report keeps it, without secrets.
pub fn panic_entry(
    at: SystemTime,
    thread: Option<&str>,
    message: &str,
    location: Option<&str>,
    backtrace: &str,
) -> String {
    let thread = thread.unwrap_or("unnamed");
    let mut entry = format!("== Panic at {} on thread '{thread}'\n", time(at));
    entry.push_str(message);
    entry.push('\n');
    if let Some(location) = location {
        entry.push_str(&format!("at {location}\n"));
    }
    entry.push_str("\nBacktrace:\n");
    entry.push_str(backtrace);
    if !entry.ends_with('\n') {
        entry.push('\n');
    }
    entry.push('\n');
    crate::audit::redact_text(&entry)
}

/// The first lines of a report: what wrote it and when that run started.
pub fn report_head(version: &str, started: SystemTime) -> String {
    format!(
        "Ovra {version} crash report\nSystem: {} {}\nStarted: {}\n\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        time(started),
    )
}

/// An error the window's page did not catch, without secrets.
pub(crate) fn window_entry(at: SystemTime, text: &str) -> String {
    let mut text = text.trim_end();
    if text.len() > MAX_WINDOW_ERROR {
        let mut end = MAX_WINDOW_ERROR;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text = &text[..end];
    }
    crate::audit::redact_text(&format!("== Window error at {}\n{text}\n\n", time(at)))
}

fn time(at: SystemTime) -> String {
    jiff::Timestamp::try_from(at).map_or_else(|_| "an unknown time".to_owned(), |t| t.to_string())
}

#[cfg(test)]
mod tests;
