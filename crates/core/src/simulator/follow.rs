//! A simulator in use writes into the task's log (`docs/specs/logs.md`):
//! its installed apps' log lines as they come, and a red line for each new
//! crash report. One stream a device, handed to every log source on it:
//! the project's (started from the Simulator tab) and each session's that
//! uses it.

use std::collections::{HashMap, HashSet};
use std::sync::PoisonError;
use std::time::Duration;

use crate::Core;
use crate::core::WeakCore;
use crate::logs::NewSource;
use crate::protocol::agents::SessionId;
use crate::protocol::logs::{LogLevel, LogSourceKind};
use crate::protocol::projects::ProjectId;
use crate::protocol::simulator::{DeviceId, SimCrash, SimLogLine};

/// How often new crash reports are looked for.
const CRASH_EVERY: Duration = Duration::from_secs(5);
/// How far back a look for crash reports goes.
const CRASH_WINDOW: u32 = 600;

/// The stream of one device and the log sources it writes to.
#[derive(Debug)]
pub(super) struct Following {
    sources: Vec<String>,
    task: tokio::task::AbortHandle,
    /// Tells this stream's own end from a later one's.
    generation: u64,
}

impl Core {
    /// Makes `device`'s lines go into the log of `session` (or of the
    /// project, with none), starting its stream if none runs.
    pub(super) fn follow_device(
        &self,
        device: &DeviceId,
        project: &ProjectId,
        session: Option<&SessionId>,
    ) {
        let key = match session {
            Some(session) => format!("{}/{}", device.as_str(), session.0),
            None => device.as_str().to_owned(),
        };
        let known = format!("device:{key}");
        let state = self.simulator_state();
        // Every use comes here: the Simulator tab shows the open task's.
        state.used(device, project, session);
        let mut following = state
            .following
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if following
            .get(device)
            .is_some_and(|f| f.sources.contains(&known))
        {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let id = self.logs().add(
            NewSource {
                project: project.clone(),
                session: session.cloned(),
                kind: LogSourceKind::Device,
                key,
                label: "Simulator".to_owned(),
            },
            None,
        );
        match following.get_mut(device) {
            Some(known) => known.sources.push(id),
            None => {
                let generation = state.generation();
                let task = runtime.spawn(stream(self.downgrade(), device.clone(), generation));
                following.insert(
                    device.clone(),
                    Following {
                        sources: vec![id],
                        task: task.abort_handle(),
                        generation,
                    },
                );
            }
        }
    }

    /// Stops following `device`: its sources write no more.
    pub(super) fn unfollow_device(&self, device: &DeviceId) {
        let gone = self
            .simulator_state()
            .following
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(device);
        if let Some(gone) = gone {
            gone.task.abort();
            for id in &gone.sources {
                self.logs().end(id);
            }
        }
    }
}

/// Reads `device`'s lines until its stream ends, then ends its sources.
async fn stream(core: WeakCore, device: DeviceId, generation: u64) {
    let opened = match core.upgrade() {
        Some(core) => {
            let lines = core.simulators().follow(&device).await;
            let crashes = core.simulators().crashes(&device, CRASH_WINDOW).await;
            lines.map(|l| (l, crashes.unwrap_or_default()))
        }
        None => return,
    };
    if let Ok((mut lines, before)) = opened {
        // Reports from before are no news.
        let mut seen: HashSet<String> = before.into_iter().map(|c| c.id).collect();
        let mut tick = tokio::time::interval(CRASH_EVERY);
        tick.tick().await;
        loop {
            tokio::select! {
                line = lines.recv() => {
                    let Some(line) = line else { break };
                    let Some(core) = core.upgrade() else { return };
                    let (level, text) = said(&line);
                    push(&core, &device, level, &text);
                }
                _ = tick.tick() => {
                    let Some(core) = core.upgrade() else { return };
                    let found = core.simulators().crashes(&device, CRASH_WINDOW).await;
                    for crash in found.unwrap_or_default().into_iter().rev() {
                        if seen.insert(crash.id.clone()) {
                            push(&core, &device, Some(LogLevel::Error), &crashed(&crash));
                        }
                    }
                }
            }
        }
    }
    // Ended by itself (the simulator stopped): ends its sources, unless a
    // later stream took the device meanwhile.
    let Some(core) = core.upgrade() else { return };
    let mine = core
        .simulator_state()
        .following
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&device)
        .is_some_and(|f| f.generation == generation);
    if mine {
        core.unfollow_device(&device);
    }
}

fn push(core: &Core, device: &DeviceId, level: Option<LogLevel>, text: &str) {
    let sources: Vec<String> = core
        .simulator_state()
        .following
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(device)
        .map(|f| f.sources.clone())
        .unwrap_or_default();
    for id in &sources {
        core.logs().push(id, level, text);
    }
}

/// A line's level and text: `Demo: Login failed: 401`.
fn said(line: &SimLogLine) -> (Option<LogLevel>, String) {
    let level = match line.level.as_str() {
        "error" | "fault" => Some(LogLevel::Error),
        "debug" => Some(LogLevel::Debug),
        "info" => Some(LogLevel::Info),
        // `default` is what `print` and most loggers write: its words say.
        _ => None,
    };
    (level, format!("{}: {}", line.process, line.message))
}

/// A crash as one line: `Demo crashed: EXC_CRASH (SIGABRT) at Demo main + 1`.
fn crashed(crash: &SimCrash) -> String {
    let mut text = format!("{} crashed: {}", crash.app, crash.exception);
    if let Some(frame) = crash.frames.first() {
        text.push_str(" at ");
        text.push_str(frame);
    }
    text
}

/// Devices followed now.
pub(super) type Followed = HashMap<DeviceId, Following>;
