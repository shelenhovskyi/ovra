//! Build and device places for the whole app
//! (`docs/specs/computer-limits.md`, "Places and queues"). A build or a
//! simulator boot an agent runs takes a place; when none is free, or memory
//! is short, the call is turned back with words that say it waits, the
//! agent stops or does other work, and Ovra tells it when a place is free
//! and keeps that place for it a while. Nothing here ever holds a hook: a
//! held hook would hold the agent's whole connection.

pub(crate) mod needs;

use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::Instant;

use crate::Core;
use crate::protocol::agents::{MessageFrom, SessionId};
use crate::protocol::computer::{Wait, WaitFor};
use crate::protocol::projects::ProjectId;
use crate::protocol::simulator::DeviceId;

/// How long a place freed for a waiting agent stays kept for it.
const KEPT_FOR: Duration = Duration::from_secs(180);
/// How long the count of running simulators is trusted.
const BOOTED_FRESH: Duration = Duration::from_secs(5);

/// What a place is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Build,
    Device,
}

impl Kind {
    fn of(self) -> WaitFor {
        match self {
            Self::Build => WaitFor::Build,
            Self::Device => WaitFor::Device,
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Places(Mutex<Inner>);

#[derive(Debug, Default)]
struct Inner {
    /// Places taken by a call that runs; `call` is the agent's id for it,
    /// or the id of a long run Ovra runs for it.
    held: Vec<Held>,
    /// Agents told to wait, oldest first.
    waiting: Vec<Waiter>,
    /// Places freed for an agent that waited, until it comes back.
    kept: Vec<Kept>,
    /// Running simulators and emulators, and when that was read.
    booted: Option<(usize, Instant)>,
    /// Calls that make a simulator, with every simulator there was before:
    /// what they made is the project's when they end.
    making: Vec<Making>,
}

#[derive(Debug, Clone)]
struct Making {
    session: SessionId,
    project: ProjectId,
    call: Option<String>,
    before: Vec<DeviceId>,
}

#[derive(Debug, Clone)]
struct Held {
    session: SessionId,
    project: ProjectId,
    call: Option<String>,
    kind: Kind,
    /// A long run (`run_long`): it outlives its turn and its session's
    /// process, so only its own end frees the place.
    long: bool,
    /// For a device place: the simulators that ran before the call, so
    /// one it started is known as the agents' when it ends.
    before: Option<Vec<DeviceId>>,
}

#[derive(Debug, Clone)]
struct Waiter {
    session: SessionId,
    kind: Option<Kind>,
    since: Instant,
}

#[derive(Debug, Clone)]
struct Kept {
    session: SessionId,
    kind: Kind,
    until: Instant,
}

impl Places {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn limit(core: &Core, kind: Kind) -> usize {
    let n = match kind {
        Kind::Build if crate::computer::battery::builds_wait(core) => 0,
        Kind::Build => crate::computer::builds(core),
        Kind::Device => crate::computer::devices(core),
    };
    usize::try_from(n).unwrap_or(usize::MAX)
}

/// Running simulators, read again when older than [`BOOTED_FRESH`]; none
/// where the computer has none.
async fn booted(core: &Core) -> usize {
    let now = Instant::now();
    if let Some((n, at)) = core.places().lock().booted
        && now.duration_since(at) < BOOTED_FRESH
    {
        return n;
    }
    let n = running(core).await.len();
    core.places().lock().booted = Some((n, now));
    n
}

/// The simulators that run now; none where the computer has none.
async fn running(core: &Core) -> Vec<DeviceId> {
    match core.simulators().find().await {
        Ok(found) if found.available => found
            .devices
            .into_iter()
            .filter(|d| d.booted)
            .map(|d| d.id)
            .collect(),
        _ => Vec::new(),
    }
}

/// Whether `project`'s agents have a simulator running already: copies of
/// one task, and the project's other tasks, share it instead of starting
/// another.
async fn has_own_device(core: &Core, project: &ProjectId) -> bool {
    let mine = crate::simulator::agents_devices(core, project);
    if mine.is_empty() {
        return false;
    }
    match core.simulators().find().await {
        Ok(found) => found
            .devices
            .iter()
            .any(|d| d.booted && mine.contains(&d.id)),
        Err(_) => false,
    }
}

impl Inner {
    fn in_use(&self, kind: Kind, booted: usize) -> usize {
        let held = self.held.iter().filter(|h| h.kind == kind).count();
        let kept = self.kept.iter().filter(|k| k.kind == kind).count();
        match kind {
            Kind::Build => held + kept,
            // A boot that runs may already show as booted: counted twice
            // for a moment, never too few.
            Kind::Device => booted + held + kept,
        }
    }

    /// Someone else waited first for `kind`.
    fn others_first(&self, session: &SessionId, kind: Kind) -> bool {
        self.waiting
            .iter()
            .any(|w| &w.session != session && w.kind == Some(kind))
    }

    fn line(&self, session: &SessionId, kind: Option<Kind>) -> usize {
        let place = self
            .waiting
            .iter()
            .filter(|w| w.kind == kind)
            .position(|w| &w.session == session)
            .unwrap_or(self.waiting.len());
        place + 1
    }

    fn wait(&mut self, session: &SessionId, kind: Option<Kind>) -> usize {
        if !self
            .waiting
            .iter()
            .any(|w| &w.session == session && w.kind == kind)
        {
            self.waiting.push(Waiter {
                session: session.clone(),
                kind,
                since: Instant::now(),
            });
        }
        self.line(session, kind)
    }

    /// Until when a place is kept for `session`, if one is; it stays kept.
    fn kept_for(&mut self, session: &SessionId, kind: Kind) -> Option<Instant> {
        let now = Instant::now();
        self.kept.retain(|k| k.until > now);
        self.kept
            .iter()
            .find(|k| &k.session == session && k.kind == kind)
            .map(|k| k.until)
    }

    /// Takes the place kept for `session`, if any: until when it was kept.
    fn take_kept(&mut self, session: &SessionId, kind: Kind) -> Option<Instant> {
        let now = Instant::now();
        self.kept.retain(|k| k.until > now);
        let i = self
            .kept
            .iter()
            .position(|k| &k.session == session && k.kind == kind)?;
        Some(self.kept.remove(i).until)
    }
}

/// Takes the places `command` needs for `session`'s call `call`; the words
/// that turn the call back when it must wait.
pub(crate) async fn take(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    call: Option<&str>,
    command: &str,
) -> Result<(), String> {
    take_as(core, session, project, call, command, Take::Call).await
}

/// [`take`] for the long run `run` Ovra runs for `session`: its places
/// free when it ends ([`call_ended`] with its id), not with the turn or
/// the session.
pub(crate) async fn take_long(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    run: &str,
    command: &str,
) -> Result<(), String> {
    take_as(core, session, project, Some(run), command, Take::Long).await
}

/// Whether [`take_long`] would take its places now, taking none: a run
/// that would wait is turned back before the person is asked about it,
/// with the same words, and waits in line as one turned back after.
pub(crate) async fn check_long(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    command: &str,
) -> Result<(), String> {
    take_as(core, session, project, None, command, Take::Check).await
}

/// How [`take_as`] takes its places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Take {
    /// For a call of the agent's: freed with the turn or the session.
    Call,
    /// For a long run: freed when it ends.
    Long,
    /// Only whether they are free; nothing is taken or kept.
    Check,
}

async fn take_as(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
    call: Option<&str>,
    command: &str,
    take: Take,
) -> Result<(), String> {
    let needs = needs::of(command);
    if let Some(change) = needs.change {
        if let Some(why) = crate::simulator::refuse_change(core, project, change).await {
            return Err(why);
        }
        if change == needs::SimChange::Create
            && take != Take::Check
            && let Ok(found) = core.simulators().find().await
        {
            core.places().lock().making.push(Making {
                session: session.clone(),
                project: project.clone(),
                call: call.map(str::to_owned),
                before: found.devices.into_iter().map(|d| d.id).collect(),
            });
        }
    }
    if !needs.any() {
        return Ok(());
    }
    let own_device = needs.device && has_own_device(core, project).await;
    let before = if needs.device && !own_device {
        let running = running(core).await;
        core.places().lock().booted = Some((running.len(), Instant::now()));
        Some(running)
    } else {
        None
    };
    let booted = before.as_ref().map_or(0, Vec::len);
    let short = crate::orchestration::memory_guard(core) && crate::resources::memory_short(core);
    let mut kinds = Vec::new();
    if needs.device && !own_device {
        kinds.push(Kind::Device);
    }
    if needs.build {
        kinds.push(Kind::Build);
    }
    let limits: Vec<(Kind, usize)> = kinds.iter().map(|k| (*k, limit(core, *k))).collect();
    let answer = {
        let places = core.places();
        let mut inner = places.lock();
        let mut taken = Vec::new();
        // Places that were kept for it, and until when.
        let mut was_kept = Vec::new();
        let mut refused = None;
        for (kind, limit) in limits {
            let kept = match take {
                Take::Check => inner.kept_for(session, kind),
                _ => inner.take_kept(session, kind),
            };
            if let Some(until) = kept {
                taken.push(kind);
                was_kept.push((kind, until));
                continue;
            }
            if short {
                refused = Some(None);
                break;
            }
            if inner.in_use(kind, booted) >= limit || inner.others_first(session, kind) {
                refused = Some(Some(kind));
                break;
            }
            taken.push(kind);
        }
        match refused {
            None if take == Take::Check => Ok(()),
            None => {
                inner.waiting.retain(|w| &w.session != session);
                for kind in taken {
                    inner.held.push(Held {
                        session: session.clone(),
                        project: project.clone(),
                        call: call.map(str::to_owned),
                        kind,
                        long: take == Take::Long,
                        before: (kind == Kind::Device).then(|| before.clone()).flatten(),
                    });
                }
                Ok(())
            }
            Some(kind) => {
                // What was kept for it stays kept, as long as it was.
                for (kind, until) in was_kept.into_iter().filter(|_| take != Take::Check) {
                    inner.kept.push(Kept {
                        session: session.clone(),
                        kind,
                        until,
                    });
                }
                let line = inner.wait(session, kind);
                Err(words(kind, line, &kind.map(|k| limits_word(core, k))))
            }
        }
    };
    if answer.is_err() {
        crate::resources::waits_changed(core);
    }
    answer
}

/// Why a place is not free: the limit is reached, or builds wait for
/// mains power.
fn limits_word(core: &Core, kind: Kind) -> String {
    let full = |n: String| format!("{n} already run on this computer, the most the person allows");
    match kind {
        Kind::Build if crate::computer::battery::builds_wait(core) => {
            "the computer runs on battery, and the person lets builds wait for mains power"
                .to_owned()
        }
        Kind::Build => full(format!("{} builds", crate::computer::builds(core))),
        Kind::Device => full(format!("{} simulators", crate::computer::devices(core))),
    }
}

/// What the agent reads when its call must wait.
fn words(kind: Option<Kind>, line: usize, limit: &Option<String>) -> String {
    let what = match kind {
        Some(Kind::Build) => "a build place",
        Some(Kind::Device) => "a simulator place",
        None => "memory",
    };
    let why = match (kind, limit) {
        (Some(_), Some(limit)) => limit.clone(),
        _ => "memory is short on this computer".to_owned(),
    };
    format!(
        "Ovra: this waits for {what} ({}): {why}. Don't run it another way. Do other work that \
         needs no build or simulator, or end your turn: Ovra tells you when it can run, and \
         keeps the place for you for 3 minutes.",
        ordinal(line)
    )
}

fn ordinal(n: usize) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix} in line")
}

/// `session`'s call `call` ended: its places free.
pub(crate) fn call_ended(core: &Core, session: &SessionId, call: Option<&str>) {
    made(core, |m| &m.session == session && m.call.as_deref() == call);
    let gone = {
        let places = core.places();
        let mut inner = places.lock();
        let (gone, kept): (Vec<Held>, Vec<Held>) = std::mem::take(&mut inner.held)
            .into_iter()
            .partition(|h| &h.session == session && h.call.as_deref() == call);
        inner.held = kept;
        gone
    };
    released(core, gone);
}

/// The calls `ended` picks made simulators: those are their project's.
fn made(core: &Core, ended: impl Fn(&Making) -> bool) {
    let gone: Vec<Making> = {
        let places = core.places();
        let mut inner = places.lock();
        let (gone, kept) = std::mem::take(&mut inner.making)
            .into_iter()
            .partition(|m| ended(m));
        inner.making = kept;
        gone
    };
    if gone.is_empty() {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let core = core.clone();
    runtime.spawn(async move {
        let Ok(found) = core.simulators().find().await else {
            return;
        };
        for m in gone {
            let new: Vec<DeviceId> = found
                .devices
                .iter()
                .map(|d| d.id.clone())
                .filter(|d| !m.before.contains(d))
                .collect();
            crate::simulator::made(&core, &m.project, &new);
        }
    });
}

/// Places `gone` freed: a simulator a device call started is the agents'
/// (shared with their project, turned off when idle), and waiters are told.
fn released(core: &Core, gone: Vec<Held>) {
    if gone.is_empty() {
        return;
    }
    // A finished boot leaves a running simulator: read it again.
    core.places().lock().booted = None;
    let started: Vec<(SessionId, ProjectId, Vec<DeviceId>)> = gone
        .into_iter()
        .filter_map(|h| Some((h.session, h.project, h.before?)))
        .collect();
    if !started.is_empty()
        && let Ok(runtime) = tokio::runtime::Handle::try_current()
    {
        let core = core.clone();
        runtime.spawn(async move {
            let now = running(&core).await;
            for (session, project, before) in started {
                for device in now.iter().filter(|d| !before.contains(d)) {
                    crate::simulator::shell_booted(&core, device, &project, &session);
                }
            }
            freed(&core);
        });
        return;
    }
    freed(core);
}

/// `session`'s turn ended: the places its calls held free (a call cut
/// short never reports its end).
pub(crate) fn turn_ended(core: &Core, session: &SessionId) {
    made(core, |m| &m.session == session);
    let gone = {
        let places = core.places();
        let mut inner = places.lock();
        let (gone, kept): (Vec<Held>, Vec<Held>) = std::mem::take(&mut inner.held)
            .into_iter()
            .partition(|h| &h.session == session && h.call.is_some() && !h.long);
        inner.held = kept;
        gone
    };
    released(core, gone);
}

/// `session` ended: what it held, waited for or was kept goes; a long run
/// that goes on keeps its place until it ends.
pub(crate) fn session_ended(core: &Core, session: &SessionId) {
    made(core, |m| &m.session == session);
    let gone = {
        let places = core.places();
        let mut inner = places.lock();
        inner.waiting.retain(|w| &w.session != session);
        inner.kept.retain(|k| &k.session != session);
        let (gone, kept): (Vec<Held>, Vec<Held>) = std::mem::take(&mut inner.held)
            .into_iter()
            .partition(|h| &h.session == session && !h.long);
        inner.held = kept;
        gone
    };
    if gone.is_empty() {
        freed(core);
    } else {
        released(core, gone);
    }
}

/// A place may have freed (a call or session ended, a limit rose, memory
/// came back, a simulator stopped): the oldest waiters that fit are told,
/// and their place kept for them.
pub(crate) fn freed(core: &Core) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    if core.places().lock().waiting.is_empty() {
        return;
    }
    let core = core.clone();
    runtime.spawn(async move { tell_waiters(&core).await });
}

async fn tell_waiters(core: &Core) {
    if crate::orchestration::memory_guard(core) && crate::resources::memory_short(core) {
        return;
    }
    let devices_wait = core
        .places()
        .lock()
        .waiting
        .iter()
        .any(|w| w.kind == Some(Kind::Device));
    let booted = if devices_wait { booted(core).await } else { 0 };
    let limits = [
        (Kind::Build, limit(core, Kind::Build)),
        (Kind::Device, limit(core, Kind::Device)),
    ];
    let told: Vec<(SessionId, Option<Kind>)> = {
        let places = core.places();
        let mut inner = places.lock();
        let now = Instant::now();
        inner.kept.retain(|k| k.until > now);
        let mut told = Vec::new();
        let waiting = std::mem::take(&mut inner.waiting);
        for w in waiting {
            let fits = match w.kind {
                None => true,
                Some(kind) => {
                    let limit = limits
                        .iter()
                        .find(|(k, _)| *k == kind)
                        .map_or(0, |(_, n)| *n);
                    inner.in_use(kind, booted) < limit
                }
            };
            if fits {
                if let Some(kind) = w.kind {
                    inner.kept.push(Kept {
                        session: w.session.clone(),
                        kind,
                        until: now + KEPT_FOR,
                    });
                }
                told.push((w.session, w.kind));
            } else {
                inner.waiting.push(w);
            }
        }
        told
    };
    if told.is_empty() {
        return;
    }
    crate::resources::waits_changed(core);
    let ctx = core.agents_ctx();
    for (session, kind) in told {
        let what = match kind {
            Some(Kind::Build) => "A build place is free now and kept for you for 3 minutes",
            Some(Kind::Device) => "A simulator place is free now and kept for you for 3 minutes",
            None => "Memory is back",
        };
        let note = format!("Ovra: {what}. Run the command that waited again.");
        let parts = vec![(note, MessageFrom::Ovra)];
        let ended = core
            .sessions()
            .find(&session, |s| s.status().is_ended())
            .unwrap_or(true);
        if ended {
            continue;
        }
        // Best effort: a session that cannot take it now asks again
        // and gets the kept place.
        let _ = crate::agents::send(&ctx, session, parts);
    }
}

/// Whether a call of `project`'s agents holds a place now: a build or a
/// test may be using its simulator.
pub(crate) fn busy(core: &Core, project: &ProjectId) -> bool {
    core.places()
        .lock()
        .held
        .iter()
        .any(|h| &h.project == project)
}

/// A simulator started or stopped outside a call Ovra watched: the count
/// is read again and waiters are told if one fits.
pub(crate) fn devices_changed(core: &Core) {
    core.places().lock().booted = None;
    freed(core);
}

/// What waits now, oldest first, for the top bar and the agents' rows.
pub(crate) fn waits(core: &Core) -> (Vec<Wait>, Option<Instant>) {
    let places = core.places();
    let inner = places.lock();
    let oldest = inner.waiting.iter().map(|w| w.since).min();
    let waits = inner
        .waiting
        .iter()
        .map(|w| Wait {
            session: w.session.clone(),
            what: w.kind.map_or(WaitFor::Memory, Kind::of),
            place: u32::try_from(inner.line(&w.session, w.kind)).unwrap_or(u32::MAX),
        })
        .collect();
    (waits, oldest)
}

#[cfg(test)]
mod tests;
