//! Background extensions at work (`docs/specs/extensions.md`, "Background
//! extensions"): Ovra's events (`file.saved`, `task.started`,
//! `task.ended`) of trusted projects go to each extension on there that
//! wants them, as one JSON list on stdin per run. At most one run at a
//! time per extension; events that come during a run are folded into the
//! next one's list. A failure writes one Activity line, and five in a row
//! turn the extension off. The
//! [`LanguageServers`](crate::services::LanguageServers) service runs the
//! command; its network is its own netproxy, with the hosts the person
//! accepted.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use serde::Serialize;
use tokio::task::AbortHandle;

use super::{AcceptedExt, Event, handle};
use crate::Core;
use crate::protocol::agents::SessionId;
use crate::protocol::audit::AuditEvent;
use crate::protocol::ext::ExtEvent;
use crate::protocol::projects::ProjectId;
use crate::services::{BackgroundJob, NetProxy, NetReporter};

/// Events kept for one extension's next run; older ones are dropped.
const MAX_WAITING: usize = 64;

/// Failures in a row that turn an extension off.
pub(super) const MAX_FAILURES: u32 = 5;

/// What happened, as the core knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Happened {
    /// The person saved the file at `path` in the project.
    FileSaved {
        path: String,
    },
    TaskStarted {
        title: String,
    },
    TaskEnded {
        title: String,
        how: Ended,
    },
}

/// How a task ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Ended {
    /// Its lead finished its turn with no part still working.
    Done,
    /// Someone stopped it.
    Stopped,
    Failed,
}

/// One event as the command reads it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(super) struct Sent {
    event: Event,
    /// The project's name.
    project: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
    /// The task's title.
    #[serde(skip_serializing_if = "Option::is_none")]
    task: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ended: Option<Ended>,
}

impl Sent {
    fn new(project: String, what: Happened) -> Self {
        let (event, path, task, ended) = match what {
            Happened::FileSaved { path } => (Event::FileSaved, Some(path), None, None),
            Happened::TaskStarted { title } => (Event::TaskStarted, None, Some(title), None),
            Happened::TaskEnded { title, how } => (Event::TaskEnded, None, Some(title), Some(how)),
        };
        Self {
            event,
            project,
            path,
            task,
            ended,
        }
    }
}

/// The events waiting for each extension and its run now.
#[derive(Debug, Default)]
pub(crate) struct Queue {
    waiting: BTreeMap<String, Vec<(ProjectId, Sent)>>,
    running: BTreeMap<String, Option<AbortHandle>>,
}

impl Queue {
    /// Keeps `sent` for `ext`'s next run. `true`: no run goes on, so the
    /// caller starts one.
    fn push(&mut self, ext: &str, project: ProjectId, sent: Sent) -> bool {
        let waiting = self.waiting.entry(ext.to_owned()).or_default();
        if waiting.len() == MAX_WAITING {
            waiting.remove(0);
        }
        waiting.push((project, sent));
        if self.running.contains_key(ext) {
            return false;
        }
        self.running.insert(ext.to_owned(), None);
        true
    }

    /// The events of `ext`'s next run, all that waited; `None` ends its
    /// runs.
    fn next(&mut self, ext: &str) -> Option<Vec<(ProjectId, Sent)>> {
        match self.waiting.remove(ext) {
            Some(events) if !events.is_empty() => Some(events),
            _ => {
                self.running.remove(ext);
                None
            }
        }
    }

    /// Ends `ext`'s run now and drops what waited for it.
    fn stop(&mut self, ext: &str) {
        self.waiting.remove(ext);
        if let Some(Some(run)) = self.running.remove(ext) {
            run.abort();
        }
    }
}

/// What background runs keep: the events waiting, and the netproxy their
/// networks go through.
#[derive(Debug)]
pub(crate) struct State {
    queue: Mutex<Queue>,
    netproxy: Option<Arc<dyn NetProxy>>,
    /// Names each run's proxy.
    runs: std::sync::atomic::AtomicU64,
}

impl State {
    pub(crate) fn new(netproxy: Option<Arc<dyn NetProxy>>) -> Self {
        Self {
            queue: Mutex::default(),
            netproxy,
            runs: Default::default(),
        }
    }

    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// `what` happened in `project`: each extension on there that wants it
/// gets it. Never for an untrusted project ([`handle::on_in`]); the
/// callers never pass task copies. Returns at once, with what ends once
/// the event is handed out.
pub(crate) fn happened(
    core: &Core,
    project: &ProjectId,
    what: Happened,
) -> Option<tokio::task::JoinHandle<()>> {
    let runtime = tokio::runtime::Handle::try_current().ok()?;
    let (core, project) = (core.clone(), project.clone());
    Some(runtime.spawn(async move {
        let found = core.clone();
        let wanted = project.clone();
        let Ok((name, exts)) = tokio::task::spawn_blocking(move || {
            let name = found.project_store().get(&wanted).map(|p| p.name);
            (name, handle::on_in(&found, &wanted))
        })
        .await
        else {
            return;
        };
        let Ok(name) = name else { return };
        let sent = Sent::new(name, what);
        for ext in exts {
            let wants = ext
                .manifest
                .background
                .as_ref()
                .is_some_and(|b| b.events.contains(&sent.event));
            let id = ext.manifest.id;
            if wants
                && core
                    .ext()
                    .background
                    .queue()
                    .push(&id, project.clone(), sent.clone())
            {
                let task = tokio::spawn(runs(core.clone(), id.clone()));
                let mut queue = core.ext().background.queue();
                if let Some(slot) = queue.running.get_mut(&id) {
                    *slot = Some(task.abort_handle());
                }
            }
        }
    }))
}

/// Ends the runs of every extension that may no longer run, and drops
/// their events: it was removed or turned off, or its "Run without the
/// sandbox" was where no sandbox holds it.
pub(crate) async fn stop_off(core: &Core) {
    let running: Vec<String> = core
        .ext()
        .background
        .queue()
        .running
        .keys()
        .cloned()
        .collect();
    if running.is_empty() {
        return;
    }
    let worker = core.clone();
    let bare = core.language_servers().background_sandbox().is_none();
    let off = tokio::task::spawn_blocking(move || {
        running
            .into_iter()
            .filter(|id| handle::ready(&worker, id).is_none_or(|e| bare && !e.unsandboxed))
            .collect::<Vec<_>>()
    })
    .await
    .unwrap_or_default();
    let mut queue = core.ext().background.queue();
    for id in off {
        queue.stop(&id);
    }
}

/// Runs `ext` until no event waits for it.
async fn runs(core: Core, ext: String) {
    loop {
        let Some(events) = core.ext().background.queue().next(&ext) else {
            return;
        };
        let worker = core.clone();
        let id = ext.clone();
        let record = tokio::task::spawn_blocking(move || handle::ready(&worker, &id))
            .await
            .ok()
            .flatten();
        if let Some(record) = record {
            once(&core, record, events).await;
        }
    }
}

/// One run with `events`, and what its end changes.
async fn once(core: &Core, ext: AcceptedExt, events: Vec<(ProjectId, Sent)>) {
    let (Some(background), Some(data)) = (&ext.manifest.background, core.data_dir()) else {
        return;
    };
    let service = core.language_servers();
    let sandboxed = service.background_sandbox().is_some();
    if !sandboxed && !ext.unsandboxed {
        return;
    }
    let Some(project) = events.last().map(|(p, _)| p.clone()) else {
        return;
    };
    let sent: Vec<&Sent> = events.iter().map(|(_, s)| s).collect();
    let input = serde_json::to_vec(&sent).unwrap_or_default();
    let id = &ext.manifest.id;
    let state = &core.ext().background;
    let mut proxy = None;
    if let (true, false, Some(net)) = (sandboxed, background.hosts.is_empty(), &state.netproxy) {
        let n = state
            .runs
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let session = SessionId(format!("ext-{id}-{n}"));
        let reporter = NetReporter::new(project.clone(), session.clone(), core.sink())
            .with_core(Some(core.downgrade()));
        let started = net
            .start_hosts(session.clone(), background.hosts.clone(), reporter)
            .await;
        match started {
            Ok(started) => proxy = Some((Stop(net.clone(), session), started)),
            Err(e) => return ended(core, &ext, &project, Err(e.message)).await,
        }
    }
    let mut avoid = vec![data.to_path_buf()];
    if let Ok(projects) = core.project_store().list() {
        avoid.extend(projects.into_iter().map(|p| p.root.into()));
    }
    let job = BackgroundJob {
        ext: id.clone(),
        folder: data.join("extensions").join(id),
        data_dir: data.join("ext-data").join(id),
        interpreter: background.run.interpreter.clone(),
        entry: background.run.entry.clone(),
        input,
        proxy: proxy.as_ref().map(|(_, started)| started.clone()),
        avoid,
        unsandboxed: ext.unsandboxed,
    };
    let result = service.run_background(job).await;
    drop(proxy);
    ended(core, &ext, &project, result.map_err(|e| e.message)).await;
}

/// Stops a run's netproxy when the run ends, however it ends.
struct Stop(Arc<dyn NetProxy>, SessionId);

impl Drop for Stop {
    fn drop(&mut self) {
        self.0.stop(&self.1);
    }
}

/// Counts a failure, or clears the count; a failure writes an Activity
/// line in `project` and the fifth in a row turns `ext` off.
async fn ended(core: &Core, ext: &AcceptedExt, project: &ProjectId, result: Result<(), String>) {
    let failed = result.is_err();
    if !failed && ext.failures == 0 {
        return;
    }
    let worker = core.clone();
    let id = ext.manifest.id.clone();
    let turned_off =
        tokio::task::spawn_blocking(move || handle::count_failure(&worker, &id, failed))
            .await
            .unwrap_or(false);
    if let Err(reason) = result {
        let event = AuditEvent::ExtensionFailed {
            ext: ext.manifest.id.clone(),
            name: ext.manifest.name.clone(),
            reason,
            turned_off,
        };
        crate::audit::record(core, project, None, event);
    }
    if turned_off {
        core.emit(ExtEvent::Changed);
    }
}

#[cfg(test)]
mod tests;
