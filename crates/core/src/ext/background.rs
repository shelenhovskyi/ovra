//! Background extensions at work (`docs/specs/extensions.md`, "Background
//! extensions"): Ovra's events (`file.saved`, `task.started`,
//! `task.ended`) of trusted projects go to each extension on there that
//! wants them, as one JSON list on stdin per run. At most one run at a
//! time per extension; events that come during a run are folded into the
//! next one's list. A failure writes one Activity line, and five in a row
//! turn the extension off. Events of a project where the extension is no
//! longer on (it lost trust, was removed, or the extension is off there)
//! never reach a run, and a run with such events stops. The
//! [`LanguageServers`](crate::services::LanguageServers) service runs the
//! command; its network is its own netproxy, with the hosts the person
//! accepted.

use std::collections::{BTreeMap, BTreeSet};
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
    running: BTreeMap<String, Run>,
    /// Numbers each run's task.
    started: u64,
    /// Each extension's turn: a run task holds it from before its first
    /// run until it ends, so a run started after an abort waits until the
    /// aborted one's command was cut off.
    turns: BTreeMap<String, Arc<tokio::sync::Mutex<()>>>,
}

/// An extension's runs going on: their task, and the projects the events
/// of the run now came from.
#[derive(Debug, Default)]
struct Run {
    task: Option<AbortHandle>,
    n: u64,
    from: BTreeSet<ProjectId>,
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
        self.running.insert(ext.to_owned(), Run::default());
        true
    }

    /// The events of `ext`'s next run, all that waited; `None` ends its
    /// runs, and ends task `n` that is no longer `ext`'s.
    fn next(&mut self, ext: &str, n: u64) -> Option<Vec<(ProjectId, Sent)>> {
        let run = self.running.get_mut(ext).filter(|r| r.n == n)?;
        match self.waiting.remove(ext) {
            Some(events) if !events.is_empty() => {
                run.from = events.iter().map(|(p, _)| p.clone()).collect();
                Some(events)
            }
            _ => {
                self.running.remove(ext);
                None
            }
        }
    }

    /// Ends `ext`'s run now and drops what waited for it.
    fn stop(&mut self, ext: &str) {
        self.waiting.remove(ext);
        if let Some(Run {
            task: Some(task), ..
        }) = self.running.remove(ext)
        {
            task.abort();
        }
    }

    /// Drops `ext`'s events from projects that are `off`, and ends its run
    /// when its events came from one. `true`: events still wait and no
    /// run goes on, so the caller starts one.
    fn stop_in(&mut self, ext: &str, off: impl Fn(&ProjectId) -> bool) -> bool {
        if let Some(waiting) = self.waiting.get_mut(ext) {
            waiting.retain(|(p, _)| !off(p));
            if waiting.is_empty() {
                self.waiting.remove(ext);
            }
        }
        if !self
            .running
            .get(ext)
            .is_some_and(|r| r.from.iter().any(&off))
        {
            return false;
        }
        if let Some(Run {
            task: Some(task), ..
        }) = self.running.remove(ext)
        {
            task.abort();
        }
        self.waiting.contains_key(ext)
    }
}

/// Starts `ext`'s runs. Under the same lock as the push that asked for
/// them, so no stop can come between and let a second one start.
fn start(core: &Core, queue: &mut Queue, ext: &str) {
    queue.started += 1;
    let n = queue.started;
    let turn = queue.turns.entry(ext.to_owned()).or_default().clone();
    let task = tokio::spawn(runs(core.clone(), ext.to_owned(), n, turn));
    let run = Run {
        task: Some(task.abort_handle()),
        n,
        from: BTreeSet::new(),
    };
    queue.running.insert(ext.to_owned(), run);
}

/// What background runs keep: the events waiting, and the netproxy their
/// networks go through.
#[derive(Debug)]
pub(crate) struct State {
    queue: Mutex<Queue>,
    netproxy: Option<Arc<dyn NetProxy>>,
    /// Names each run's proxy.
    runs: std::sync::atomic::AtomicU64,
    /// Ends once the event handed out last is in the queue. Each event
    /// looks its project up on a thread of its own, so a quick second one
    /// (a task that ended right after it started) could overtake the
    /// first; it waits for this before it queues.
    last_handed: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}

impl State {
    pub(crate) fn new(netproxy: Option<Arc<dyn NetProxy>>) -> Self {
        Self {
            queue: Mutex::default(),
            netproxy,
            runs: Default::default(),
            last_handed: Mutex::default(),
        }
    }

    /// The netproxy extensions' networks go through, where there is one.
    pub(super) fn netproxy(&self) -> Option<Arc<dyn NetProxy>> {
        self.netproxy.clone()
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
    let (handed, now_handed) = tokio::sync::oneshot::channel();
    let before = core
        .ext()
        .background
        .last_handed
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace(now_handed);
    let (core, project) = (core.clone(), project.clone());
    Some(runtime.spawn(async move {
        let found = core.clone();
        let wanted = project.clone();
        let looked = tokio::task::spawn_blocking(move || {
            let name = found.project_store().get(&wanted).map(|p| p.name);
            (name, handle::on_in(&found, &wanted))
        })
        .await;
        // The one before is queued, or its task ended without: either way
        // it is not left behind this one.
        if let Some(before) = before {
            let _ = before.await;
        }
        let Ok((Ok(name), exts)) = looked else {
            return;
        };
        let sent = Sent::new(name, what);
        for ext in exts {
            let wants = ext
                .manifest
                .background
                .as_ref()
                .is_some_and(|b| b.events.contains(&sent.event));
            let id = ext.manifest.id;
            let mut queue = core.ext().background.queue();
            if wants && queue.push(&id, project.clone(), sent.clone()) {
                start(&core, &mut queue, &id);
            }
        }
        let _ = handed.send(());
    }))
}

/// Ends the runs of every extension that may no longer run, and drops
/// their events: it was removed or turned off, or its "Run without the
/// sandbox" was where no sandbox holds it. Drops the events of projects
/// where an extension is no longer on (untrusted, removed, "Off in this
/// project") and ends a run with events from one.
pub(crate) async fn stop_off(core: &Core) {
    let (exts, projects) = {
        let queue = core.ext().background.queue();
        let exts: BTreeSet<String> = queue
            .running
            .keys()
            .chain(queue.waiting.keys())
            .cloned()
            .collect();
        let from = queue.running.values().flat_map(|r| r.from.iter());
        let waiting = queue.waiting.values().flatten().map(|(p, _)| p);
        let projects: BTreeSet<ProjectId> = from.chain(waiting).cloned().collect();
        (exts, projects)
    };
    if exts.is_empty() {
        return;
    }
    let worker = core.clone();
    let bare = core.language_servers().background_sandbox().is_none();
    let Ok((gone, on, checked)) = tokio::task::spawn_blocking(move || {
        let gone: BTreeSet<String> = exts
            .into_iter()
            .filter(|id| handle::ready(&worker, id).is_none_or(|e| bare && !e.unsandboxed))
            .collect();
        let on: BTreeSet<(ProjectId, String)> = projects
            .iter()
            .flat_map(|p| {
                let on = handle::on_in(&worker, p).into_iter();
                on.map(|e| (p.clone(), e.manifest.id))
            })
            .collect();
        (gone, on, projects)
    })
    .await
    else {
        return;
    };
    let mut queue = core.ext().background.queue();
    let ids: BTreeSet<String> = queue
        .running
        .keys()
        .chain(queue.waiting.keys())
        .cloned()
        .collect();
    for id in ids {
        if gone.contains(&id) {
            queue.stop(&id);
            continue;
        }
        // A project whose events came since was checked when they came.
        let off = |p: &ProjectId| checked.contains(p) && !on.contains(&(p.clone(), id.clone()));
        if queue.stop_in(&id, off) {
            start(core, &mut queue, &id);
        }
    }
}

/// Runs `ext` until no event waits for it, as its task number `n`, once
/// it has `ext`'s `turn`. Events of a project where it is no longer on are
/// dropped.
async fn runs(core: Core, ext: String, n: u64, turn: Arc<tokio::sync::Mutex<()>>) {
    let _turn = turn.lock_owned().await;
    loop {
        let Some(events) = core.ext().background.queue().next(&ext, n) else {
            return;
        };
        let worker = core.clone();
        let id = ext.clone();
        let ready = tokio::task::spawn_blocking(move || {
            let record = handle::ready(&worker, &id)?;
            let mut on = BTreeMap::new();
            let events: Vec<_> = events
                .into_iter()
                .filter(|(p, _)| {
                    *on.entry(p.clone()).or_insert_with(|| {
                        handle::on_in(&worker, p)
                            .iter()
                            .any(|e| e.manifest.id == id)
                    })
                })
                .collect();
            Some((record, events))
        })
        .await
        .ok()
        .flatten();
        let Some((record, events)) = ready.filter(|(_, e)| !e.is_empty()) else {
            continue;
        };
        match core.ext().background.queue().running.get_mut(&ext) {
            Some(run) if run.n == n => {
                run.from = events.iter().map(|(p, _)| p.clone()).collect();
            }
            _ => return,
        }
        once(&core, record, events).await;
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
            .with_core(crate::net::link(Some(core.downgrade())));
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
