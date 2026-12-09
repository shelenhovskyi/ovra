//! How much memory and CPU agent sessions take, and soft balancing
//! (`docs/specs/agent-resources.md`). While any session has not ended, the
//! core samples every [`INTERVAL`] and sends `resources.sample` per project.
//! While memory is low or the CPU stays busy, queued workers wait; running
//! agents are never stopped.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::Core;
use crate::agents::Running as RunningSession;
use crate::core::WeakCore;
use crate::protocol::agents::SessionMode;
use crate::protocol::computer::{ComputerEvent, Load, MemoryUse};
use crate::protocol::projects::ProjectId;
use crate::protocol::resources::{
    MemoryLevel, Pressure, ResourcesEvent, SessionResources, SystemLoad, Usage,
};
use crate::protocol::team::Computer;
use crate::services::{Machine, ResourceMonitor};

/// Time between samples.
pub(crate) const INTERVAL: Duration = Duration::from_secs(2);
/// Samples the CPU mean covers: 30 s.
const CPU_WINDOW: usize = 15;
const GIB: u64 = 1 << 30;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The monitor, if one is wired, and what the samples so far say.
#[derive(Debug)]
pub(crate) struct Resources {
    monitor: Option<Arc<dyn ResourceMonitor>>,
    state: Mutex<State>,
    /// Takes the next sample now instead of at the next interval.
    now: Arc<tokio::sync::Notify>,
    /// The computer's size, read once.
    machine: std::sync::OnceLock<Option<Machine>>,
}

#[derive(Debug, Default)]
struct State {
    /// A sampling loop runs.
    running: bool,
    /// The machine's CPU share of the last samples, oldest first.
    cpu: VecDeque<u32>,
    /// Swap in use at the last samples, oldest first.
    swap: VecDeque<u64>,
    pressure: Option<Pressure>,
    /// A pressure ended and queued workers start one per sample until none
    /// waits for anything but a place, so they do not all start at once and
    /// bring it back.
    ramp: bool,
    /// Projects the last sample was sent for.
    sampled: BTreeSet<ProjectId>,
    /// Prompt programs that sit idle under working agents.
    idle: prompting::Idle,
    /// The top bar's load word.
    word: crate::computer::load::Word,
    /// The load last told, to say only changes.
    load: Load,
}

impl Resources {
    pub(crate) fn new(monitor: Option<Arc<dyn ResourceMonitor>>) -> Self {
        Self {
            monitor,
            state: Mutex::default(),
            now: Arc::default(),
            machine: std::sync::OnceLock::new(),
        }
    }
}

/// The computer's size, read once; `None` without a monitor or where it
/// cannot be read.
pub(crate) fn machine(core: &Core) -> Option<Machine> {
    let resources = core.resources();
    *resources
        .machine
        .get_or_init(|| resources.monitor.as_ref().and_then(|m| m.machine()))
}

/// Whether queued workers must wait although a place may be free: memory
/// is low, the CPU is busy, or one just stopped being so and they start
/// one per sample.
pub(crate) fn holds_back(core: &Core) -> bool {
    let state = lock(&core.resources().state);
    state.pressure.is_some() || state.ramp
}

/// What queued workers wait for, as `list_agents` tells the lead: so it
/// says a queued worker waits, never that it works.
pub(crate) fn waits_for(core: &Core) -> &'static str {
    match lock(&core.resources().state).pressure {
        Some(Pressure::LowMemory) => "memory: the computer is short of it",
        Some(Pressure::BusyCpu) => "the CPU: the computer is busy",
        None => "a free place among running agents",
    }
}

/// Whether memory is short now (`docs/specs/computer-limits.md`): new
/// builds and boots wait.
pub(crate) fn memory_short(core: &Core) -> bool {
    lock(&core.resources().state).pressure == Some(Pressure::LowMemory)
}

/// The computer's load as the top bar shows it.
pub(crate) fn load(core: &Core) -> Load {
    let mut load = lock(&core.resources().state).load.clone();
    let (waits, _) = crate::places::waits(core);
    load.waits = waits;
    load.waiting_agents = waiting_agents(core);
    load
}

fn waiting_agents(core: &Core) -> u32 {
    let n = core
        .sessions()
        .not_ended()
        .into_iter()
        .filter(|s| s.queued)
        .count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// What waits changed: the load is told again, and the word may show
/// "N wait" later.
pub(crate) fn waits_changed(core: &Core) {
    // Read before the lock: places' own lock takes no other.
    let (waits, oldest) = crate::places::waits(core);
    let waiting = waiting_agents(core);
    let load = {
        let mut state = lock(&core.resources().state);
        let now = tokio::time::Instant::now();
        let pressure = state.pressure;
        state.word.see(pressure, oldest.is_some(), now);
        let mut load = state.load.clone();
        load.waits = waits;
        load.waiting_agents = waiting;
        load.waiting_long = state.word.waiting_long(now);
        if load == state.load {
            return;
        }
        state.load = load.clone();
        load
    };
    core.emit(ComputerEvent::Load(load));
}

/// Whether a sampling loop runs.
#[cfg(test)]
pub(crate) fn sampling(core: &Core) -> bool {
    lock(&core.resources().state).running
}

/// A session started or changed state: samples while any has not ended.
pub(crate) fn wake(core: &Core) {
    let resources = core.resources();
    if resources.monitor.is_none() {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    {
        let mut state = lock(&resources.state);
        if state.running {
            return;
        }
        state.running = true;
    }
    runtime.spawn(run(core.downgrade(), resources.now.clone()));
}

/// An agent process started: it shows with the next sample, taken now.
pub(crate) fn sample_now(core: &Core) {
    core.resources().now.notify_one();
}

async fn run(core: WeakCore, now: Arc<tokio::sync::Notify>) {
    let mut next = tokio::time::Instant::now();
    loop {
        // Woken early by `sample_now`; at once the first time.
        let ticked = tokio::time::timeout_at(next, now.notified()).await.is_err();
        if ticked {
            next = tokio::time::Instant::now() + INTERVAL;
        }
        let Some(core) = core.upgrade() else {
            return;
        };
        if !step(&core, ticked).await {
            return;
        }
    }
}

/// One sample; `false` once no session runs and the loop has stopped.
/// Only samples at the interval (`ticked`) count for the CPU's mean and
/// start workers after a shortage, so early ones change neither pace.
async fn step(core: &Core, ticked: bool) -> bool {
    let resources = core.resources();
    let Some(monitor) = resources.monitor.clone() else {
        return false;
    };
    let sessions = {
        // Checked under the lock `wake` takes, so a session that starts
        // now either sees the loop running or starts a new one.
        let mut state = lock(&resources.state);
        let sessions = core.sessions().not_ended();
        if sessions.is_empty() {
            let calm = state.load.state != crate::protocol::computer::LoadState::Calm;
            let gone = std::mem::take(&mut *state).sampled;
            drop(state);
            if calm {
                core.emit(ComputerEvent::Load(load(core)));
            }
            // Their lines and any pressure note go with the last session.
            for project in gone {
                emit(core, project, SystemLoad::default(), None, Vec::new());
            }
            return false;
        }
        sessions
    };
    let roots = Roots::of(core, &sessions);
    let pids = roots.pids.clone();
    let monitor_again = monitor.clone();
    let Ok(sample) = tokio::task::spawn_blocking(move || monitor.sample(&pids)).await else {
        return true;
    };
    let by_project = roots.by_project(&sample.trees);
    let due = {
        let agents = roots.agents(&sessions);
        let programs: BTreeMap<u32, &[crate::services::Prompting]> = roots
            .pids
            .iter()
            .copied()
            .zip(sample.prompting.iter().map(Vec::as_slice))
            .collect();
        let mut state = lock(&resources.state);
        prompting::due(
            &mut state.idle,
            &agents,
            &programs,
            tokio::time::Instant::now(),
        )
    };
    if !due.is_empty() {
        prompting::stop(core, monitor_again, due).await;
    }
    // Read once per sample: the person may change the level at any time.
    let at = Thresholds::of(crate::orchestration::computer(core));
    let guard = crate::orchestration::memory_guard(core);
    let (pressure, ramp, gone) = {
        let mut state = lock(&resources.state);
        if ticked {
            state.cpu.push_back(sample.system.cpu_percent);
        }
        while state.cpu.len() > CPU_WINDOW {
            state.cpu.pop_front();
        }
        if ticked {
            state.swap.push_back(sample.system.swap_used_bytes);
        }
        while state.swap.len() > CPU_WINDOW {
            state.swap.pop_front();
        }
        let before = state.pressure;
        let judged = judge(before, &sample.system, &state.cpu, at);
        state.pressure = if !guard {
            // The person turned the memory wait off.
            judged.filter(|p| *p != Pressure::LowMemory)
        } else if system_short(&sample.system, &state.swap, at) {
            Some(Pressure::LowMemory)
        } else {
            judged
        };
        if before.is_some() && state.pressure.is_none() {
            state.ramp = true;
        }
        let now: BTreeSet<ProjectId> = by_project.keys().cloned().collect();
        let gone: Vec<ProjectId> = state.sampled.difference(&now).cloned().collect();
        state.sampled = now;
        (state.pressure, state.ramp, gone)
    };
    for project in gone {
        emit(core, project, sample.system, pressure, Vec::new());
    }
    let agents_bytes = by_project
        .values()
        .flatten()
        .flat_map(|s| [s.agent, s.servers, s.browser])
        .flatten()
        .fold(0_u64, |sum, u| sum.saturating_add(u.memory_bytes));
    tell_load(core, &sample.system, agents_bytes, ticked);
    for (project, list) in by_project {
        emit(core, project, sample.system, pressure, list);
    }
    if ticked && pressure.is_none() && ramp {
        // Read again: a worker may have been queued while this sampled.
        let queued: BTreeSet<ProjectId> = core
            .sessions()
            .not_ended()
            .into_iter()
            .filter(|s| s.queued)
            .map(|s| s.project)
            .collect();
        let mut started = false;
        for project in queued {
            started |= crate::orchestration::start_next_queued(core, &project);
        }
        // Nothing waits, or only for a place: the shortage is over.
        if !started {
            lock(&resources.state).ramp = false;
        }
    }
    true
}

/// Takes the sample into the load word and says the load when it changed.
fn tell_load(core: &Core, system: &SystemLoad, agents_bytes: u64, ticked: bool) {
    let (waits, oldest) = crate::places::waits(core);
    let waiting_agents = waiting_agents(core);
    let load = {
        let mut state = lock(&core.resources().state);
        let now = tokio::time::Instant::now();
        if ticked {
            let pressure = state.pressure;
            state
                .word
                .see(pressure, oldest.is_some() || waiting_agents > 0, now);
        }
        let load = Load {
            state: state.word.shown,
            since_ms: state.word.since_ms,
            waiting_agents,
            waits,
            waiting_long: state.word.waiting_long(now),
            memory: MemoryUse {
                total_bytes: system.memory_total_bytes,
                available_bytes: system.memory_available_bytes,
                simulators_bytes: system.simulators_bytes,
                agents_bytes,
                swap_total_bytes: system.swap_total_bytes,
                swap_used_bytes: system.swap_used_bytes,
            },
        };
        // Memory moves every sample: the word, what waits and how long
        // say when to tell.
        let same = load.state == state.load.state
            && load.waits == state.load.waits
            && load.waiting_agents == state.load.waiting_agents
            && load.waiting_long == state.load.waiting_long;
        state.load = load.clone();
        if same && load.state == crate::protocol::computer::LoadState::Calm {
            return;
        }
        load
    };
    core.emit(ComputerEvent::Load(load));
    // Memory came back or a simulator stopped: waiters may go on.
    if ticked {
        crate::places::freed(core);
    }
}

fn emit(
    core: &Core,
    project: ProjectId,
    system: SystemLoad,
    pressure: Option<Pressure>,
    sessions: Vec<SessionResources>,
) {
    core.emit(ResourcesEvent::Sample {
        project,
        system,
        pressure,
        sessions,
    });
}

/// When queued workers wait, at one Computer level
/// (`docs/specs/coordinator-setup.md` §5): each pressure starts at one
/// level and ends at a kinder one, so it does not flap. Memory never goes
/// below a 1 GiB floor (1.5 GiB to end).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Thresholds {
    /// Low memory below this share of the total, in percent.
    memory_low: u64,
    /// It ends at or above this share.
    memory_ends: u64,
    /// Busy CPU at this mean share over [`CPU_WINDOW`], in percent.
    cpu_busy: u64,
    /// It ends below this mean.
    cpu_ends: u64,
    /// The system's own word that counts as short of memory.
    level: MemoryLevel,
    /// Swap in use, in percent of swap total, that counts as short of
    /// memory while it still grows.
    swap_share: u64,
}

impl Thresholds {
    pub(crate) fn of(computer: Computer) -> Self {
        let (memory_low, memory_ends, cpu_busy, cpu_ends) = match computer {
            Computer::Light => (25, 30, 60, 45),
            Computer::Balanced => (10, 15, 90, 75),
            Computer::Most => (7, 10, 95, 85),
        };
        let (level, swap_share) = match computer {
            Computer::Light => (MemoryLevel::Warn, 25),
            Computer::Balanced => (MemoryLevel::Warn, 50),
            Computer::Most => (MemoryLevel::Critical, 75),
        };
        Self {
            memory_low,
            memory_ends,
            cpu_busy,
            cpu_ends,
            level,
            swap_share,
        }
    }
}

/// Swap that grew by less than this over [`CPU_WINDOW`] is old swap the
/// system has not needed back, not swapping now: macOS keeps swapped
/// pages out long after the memory they left is free again.
const SWAP_GROWTH: u64 = 256 << 20;

/// Whether the system says memory is short although free memory may look
/// fine (`docs/specs/computer-limits.md`): its own pressure word, or swap
/// over the level's share that still grows. `swap` is swap in use of the
/// last samples, oldest first.
fn system_short(system: &SystemLoad, swap: &VecDeque<u64>, at: Thresholds) -> bool {
    if system.memory_level.is_some_and(|level| level >= at.level) {
        return true;
    }
    let total = system.swap_total_bytes;
    let used = system.swap_used_bytes;
    let oldest = swap.front().copied().unwrap_or(used);
    total > 0
        && used.saturating_mul(100) >= total.saturating_mul(at.swap_share)
        && used.saturating_sub(oldest) >= SWAP_GROWTH
}

/// What one running simulator takes once it is in use: about 7 GB each
/// on the owner's 24 GB Mac with an app and its tests running in it.
const SIMULATOR_BYTES: u64 = 6 * GIB;

/// Memory left for new work: what is free, less what running simulators
/// will still take. A simulator's resident memory reads low while its
/// pages sit in swap or the compressor, and those come back.
fn room(system: &SystemLoad) -> u64 {
    let owed = u64::from(system.simulators)
        .saturating_mul(SIMULATOR_BYTES)
        .saturating_sub(system.simulators_bytes);
    system.memory_available_bytes.saturating_sub(owed)
}

/// Whether the machine is short of memory or CPU now, given what it was.
fn judge(
    before: Option<Pressure>,
    system: &SystemLoad,
    cpu: &VecDeque<u32>,
    at: Thresholds,
) -> Option<Pressure> {
    let total = system.memory_total_bytes;
    let available = room(system);
    let low = if before == Some(Pressure::LowMemory) {
        available < (GIB + GIB / 2).max(total / 100 * at.memory_ends)
    } else {
        available < GIB.max(total / 100 * at.memory_low)
    };
    if total > 0 && low {
        return Some(Pressure::LowMemory);
    }
    let samples = u64::try_from(cpu.len()).unwrap_or(u64::MAX).max(1);
    let mean = cpu.iter().map(|&c| u64::from(c)).sum::<u64>() / samples;
    let busy = if before == Some(Pressure::BusyCpu) {
        mean >= at.cpu_ends
    } else {
        cpu.len() >= CPU_WINDOW && mean >= at.cpu_busy
    };
    busy.then_some(Pressure::BusyCpu)
}

/// The process trees to sample: per session, its agent, the pod of its
/// worktree and its browser, each where one runs.
struct Roots {
    pids: Vec<u32>,
    /// Per session, where its parts are in `pids`.
    sessions: Vec<(ProjectId, SessionParts)>,
}

struct SessionParts {
    session: crate::protocol::agents::SessionId,
    agent: Option<usize>,
    servers: Option<usize>,
    browser: Option<usize>,
}

impl Roots {
    fn of(core: &Core, sessions: &[RunningSession]) -> Self {
        let mut pids = Vec::new();
        let mut at = |pid: Option<u32>| {
            pid.map(|pid| {
                pids.push(pid);
                pids.len() - 1
            })
        };
        let mut parts = Vec::new();
        for s in sessions {
            // Pods of the main checkout are the person's, not the direct
            // session's.
            let pod = match (&s.cwd, s.mode) {
                (Some(cwd), SessionMode::Isolated) => core.dev_servers().pod_pid(cwd),
                _ => None,
            };
            let part = SessionParts {
                session: s.id.clone(),
                agent: at(s.pid),
                servers: at(pod),
                browser: at(core.browser_state().pid(&s.id)),
            };
            parts.push((s.project.clone(), part));
        }
        Self {
            pids,
            sessions: parts,
        }
    }

    /// Each session whose agent runs, with its agent's pid.
    fn agents(&self, sessions: &[RunningSession]) -> Vec<(RunningSession, u32)> {
        self.sessions
            .iter()
            .zip(sessions)
            .filter_map(|((_, part), s)| Some((s.clone(), *self.pids.get(part.agent?)?)))
            .collect()
    }

    fn by_project(&self, trees: &[Option<Usage>]) -> BTreeMap<ProjectId, Vec<SessionResources>> {
        let usage = |at: Option<usize>| at.and_then(|i| trees.get(i).copied().flatten());
        let mut out: BTreeMap<ProjectId, Vec<SessionResources>> = BTreeMap::new();
        for (project, part) in &self.sessions {
            out.entry(project.clone())
                .or_default()
                .push(SessionResources {
                    session: part.session.clone(),
                    agent: usage(part.agent),
                    servers: usage(part.servers),
                    browser: usage(part.browser),
                });
        }
        out
    }
}

mod prompting;

#[cfg(test)]
mod tests;
