//! One cap for the whole app (CLAUDE.md, ADR 0006 rules,
//! `docs/specs/computer-limits.md`): at most [`limit`] agents work at once,
//! whichever project and task they belong to. A
//! worker or a person's start beyond it waits `queued` and starts when a
//! place frees, oldest first (`docs/specs/review-check.md`). Both are
//! checked and their place taken under the one lock, so starts at the same
//! moment never pass the cap together. Research sessions (ADR 0013) have a
//! cap of their own, from the user's settings, and never count against the
//! other.

use super::{State, prepare, tasks};
use crate::Core;
use crate::agents;
use crate::protocol::agents::{AgentCapacity, AgentLimit, AgentStatus, AgentsEvent, SessionMode};
use crate::protocol::computer::ComputerEvent;
use crate::protocol::projects::ProjectId;
use crate::protocol::team::Computer;
use crate::protocol::{ErrorCode, ProtocolError};
use crate::resources;
use crate::services::{Machine, ToolRole};

/// Agents that may work at once in all projects together at each Computer
/// level (`docs/specs/computer-limits.md`), unless the person chose another
/// number, from [`MIN_LIMIT`] to [`MAX_LIMIT`]: Light two; Balanced as
/// many as the computer fits with two cores and 4 GiB each, at least
/// three; Most of it one core and 2 GiB each, at least six. A computer
/// whose size is unknown counts as a small one.
pub(crate) fn default_limit(computer: Computer, machine: Option<Machine>) -> u32 {
    let fits = |cpus_each: u32, gib_each: u64| {
        machine.map_or(0, |m| {
            // Systems report a little less than the memory fitted: 16 GB
            // reads about 15.4 GiB, which counts as 16.
            let gib = m.memory_total_bytes.div_ceil(1 << 30);
            let by_memory = gib / gib_each;
            (m.cpus / cpus_each).min(u32::try_from(by_memory).unwrap_or(u32::MAX))
        })
    };
    match computer {
        Computer::Light => 2,
        Computer::Balanced => fits(2, 4).clamp(3, MAX_LIMIT),
        Computer::Most => fits(1, 2).clamp(6, MAX_LIMIT),
    }
}

/// [`default_limit`] on this computer.
fn default_here(core: &Core, computer: Computer) -> u32 {
    default_limit(computer, resources::machine(core))
}
pub(crate) const MIN_LIMIT: u32 = 1;
/// Each agent is a `claude` process with its own worktree, using the
/// person's plan limits; past this many, reviews pile up faster than anyone
/// reads them.
pub(crate) const MAX_LIMIT: u32 = 8;

/// How many agents may work at once in all projects together now: the
/// person's number, or fewer on battery when they asked for that.
pub(crate) fn limit(core: &Core) -> usize {
    crate::computer::battery::agents(core, chosen(core))
}

/// The person's number (or the level's) of agents at once.
fn chosen(core: &Core) -> usize {
    let state = core.orchestration_state();
    if let Some(limit) = state.lock().limit {
        return limit;
    }
    let as_usize = |n: u32| usize::try_from(n).unwrap_or(1);
    // A failed read gives the default this once and is tried again.
    let Ok(settings) = core.project_store().agent_settings() else {
        return as_usize(default_here(core, Computer::default()));
    };
    // The person's own number wins over the Computer level's.
    let chosen = settings
        .max_working
        .filter(|n| (MIN_LIMIT..=MAX_LIMIT).contains(n))
        .unwrap_or_else(|| default_here(core, settings.computer));
    // A `set_limit` that ran meanwhile wins over what was read before it.
    *state.lock().limit.get_or_insert(as_usize(chosen))
}

/// The limit and its range, as `agents.limit` answers.
pub(crate) fn view(core: &Core) -> AgentLimit {
    let default = default_here(core, computer(core));
    AgentLimit {
        limit: u32::try_from(chosen(core)).unwrap_or(default),
        default,
        min: MIN_LIMIT,
        max: MAX_LIMIT,
    }
}

/// Whether new work waits while memory is short ("Wait when memory is
/// short", on by default).
pub(crate) fn memory_guard(core: &Core) -> bool {
    core.project_store()
        .agent_settings()
        .map_or(true, |s| !s.memory_guard_off)
}

/// The Computer level now; an unreadable setting is the default.
pub(crate) fn computer(core: &Core) -> Computer {
    core.project_store()
        .agent_settings()
        .map(|s| s.computer)
        .unwrap_or_default()
}

/// `team.set_computer` and `computer.set`'s level: saves the level, which
/// replaces every number of the person's own ("Custom"); a higher cap
/// starts queued workers.
pub(crate) fn set_computer(core: &Core, computer: Computer) -> Result<(), ProtocolError> {
    let store = core.project_store();
    {
        let state = core.orchestration_state();
        let mut guard = state.lock();
        crate::agents::change_settings(store, |s| {
            s.computer = computer;
            s.max_working = None;
            s.builds_at_once = None;
            s.devices_at_once = None;
            s.idle_device_off_min = None;
            Ok(())
        })?;
        // Read again from the settings at the next use.
        guard.limit = None;
    }
    core.emit(AgentsEvent::LimitChanged(view(core)));
    // Settings > Computer shows the level and the agents' number too.
    core.emit(ComputerEvent::Changed(crate::computer::limits(core)));
    for project in store.list().unwrap_or_default() {
        start_queued(core, &project.id);
    }
    // Builds and simulators the level now lets run go on.
    crate::places::freed(core);
    Ok(())
}

/// `agents.set_limit`: saves the person's choice; a higher limit starts
/// queued workers in every project.
pub(crate) fn set_limit(core: &Core, limit: u32) -> Result<AgentLimit, ProtocolError> {
    if !(MIN_LIMIT..=MAX_LIMIT).contains(&limit) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!("the limit must be between {MIN_LIMIT} and {MAX_LIMIT}"),
        ));
    }
    let store = core.project_store();
    {
        // Saved and cached under one lock, so the store and the cap agree
        // when two changes come at once.
        let machine = resources::machine(core);
        let state = core.orchestration_state();
        let mut guard = state.lock();
        crate::agents::change_settings(store, |s| {
            s.max_working = (limit != default_limit(s.computer, machine)).then_some(limit);
            Ok(())
        })?;
        guard.limit = usize::try_from(limit).ok();
    }
    let view = view(core);
    core.emit(AgentsEvent::LimitChanged(view));
    core.emit(ComputerEvent::Changed(crate::computer::limits(core)));
    // Done either way; a project list that fails only leaves workers
    // waiting until the next place frees.
    for project in store.list().unwrap_or_default() {
        start_queued(core, &project.id);
    }
    Ok(view)
}

/// How many agents of `project` work and wait now.
pub(crate) fn capacity(core: &Core, project: &ProjectId) -> AgentCapacity {
    let limit = limit(core);
    let state = core.orchestration_state();
    let guard = state.lock();
    let (working, queued) = count(core, &guard, project);
    let research = research_count(core, &guard, project);
    drop(guard);
    let n = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    AgentCapacity {
        working: n(working),
        limit: n(limit),
        queued: n(queued),
        research_working: n(research),
        research_limit: research_limit(core),
        waiting: waiting(core, project),
    }
}

/// Research sessions (ADR 0013) that may work at once in one project,
/// unless the person chose another number, from 0 (none) to
/// [`MAX_RESEARCH_LIMIT`]. They read and search only, so they get places
/// of their own, but each still uses the person's plan.
const DEFAULT_RESEARCH_LIMIT: u32 = 2;
const MIN_RESEARCH_LIMIT: u32 = 0;
const MAX_RESEARCH_LIMIT: u32 = 5;

/// The research cap now; an unreadable setting allows none.
fn research_limit(core: &Core) -> u32 {
    core.project_store().agent_settings().map_or(0, |settings| {
        settings
            .research_limit
            .filter(|n| (MIN_RESEARCH_LIMIT..=MAX_RESEARCH_LIMIT).contains(n))
            .unwrap_or(DEFAULT_RESEARCH_LIMIT)
    })
}

fn research_view_of(limit: u32) -> AgentLimit {
    AgentLimit {
        limit,
        default: DEFAULT_RESEARCH_LIMIT,
        min: MIN_RESEARCH_LIMIT,
        max: MAX_RESEARCH_LIMIT,
    }
}

/// The research cap and its range, as `agents.research_limit` answers.
pub(crate) fn research_view(core: &Core) -> AgentLimit {
    research_view_of(research_limit(core))
}

/// `agents.set_research_limit`: saves the person's choice. Under the
/// orchestration lock, so no research start counts against a cap half
/// changed.
pub(crate) fn set_research_limit(core: &Core, limit: u32) -> Result<AgentLimit, ProtocolError> {
    if !(MIN_RESEARCH_LIMIT..=MAX_RESEARCH_LIMIT).contains(&limit) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            format!(
                "the research limit must be between {MIN_RESEARCH_LIMIT} and {MAX_RESEARCH_LIMIT}"
            ),
        ));
    }
    {
        let state = core.orchestration_state();
        let _guard = state.lock();
        let store = core.project_store();
        crate::agents::change_settings(store, |s| {
            s.research_limit = (limit != DEFAULT_RESEARCH_LIMIT).then_some(limit);
            Ok(())
        })?;
    }
    let view = research_view_of(limit);
    core.emit(AgentsEvent::ResearchLimitChanged(view));
    // Checks before Keep that waited for a place may start.
    super::checker::start_waiting(core, None);
    Ok(view)
}

/// Research sessions of `project` that work, and starts that took a place.
/// One that waits idle for the person does no work, like a person's own
/// direct session.
fn research_count(core: &Core, state: &State, project: &ProjectId) -> usize {
    let working = core
        .sessions()
        .active(project)
        .into_iter()
        .filter(|(_, status, _, mode)| {
            *mode == SessionMode::Research && *status != AgentStatus::Idle
        })
        .count();
    working + state.reserved_research.get(project).copied().unwrap_or(0)
}

/// Whether a session of `mode` would find a place in `project` now.
pub(super) fn has_room(core: &Core, project: &ProjectId, mode: SessionMode) -> bool {
    // Read before the lock, which `limit` takes too.
    let limit = match mode {
        SessionMode::Research => usize::try_from(research_limit(core)).unwrap_or(usize::MAX),
        _ => limit(core),
    };
    let state = core.orchestration_state();
    let guard = state.lock();
    let working = match mode {
        SessionMode::Research => research_count(core, &guard, project),
        _ => count(core, &guard, project).0,
    };
    working < limit
}

/// The queued sessions of `project` in the order [`start`] takes them
/// ([`crate::agents::Sessions::dequeue`]: oldest first).
fn waiting(core: &Core, project: &ProjectId) -> Vec<crate::protocol::agents::SessionId> {
    core.sessions()
        .active(project)
        .into_iter()
        .filter(|(_, status, _, _)| *status == AgentStatus::Queued)
        .map(|(id, _, _, _)| id)
        .collect()
}

/// Agents of every project that work, and workers of `project` that wait
/// for a place: the cap is one for the whole app.
/// Coordinators do not count: they only plan and wait for their workers,
/// and counting them would let three tasks block each other's workers for
/// good. A worker that asked for review and waits idle for the person does
/// no work either, nor does a person's own session that waits idle for
/// their reply; a message wakes either again, even at the cap.
pub(super) fn count(core: &Core, state: &State, project: &ProjectId) -> (usize, usize) {
    let mut projects = core.sessions().active_projects();
    projects.extend(state.reserved.keys().cloned());
    projects.extend(state.tasks.iter().map(|t| t.project.clone()));
    projects.insert(project.clone());
    let (mut working, mut queued) = (0, 0);
    for each in &projects {
        let (work, wait) = count_one(core, state, each);
        working += work;
        if each == project {
            queued = wait;
        }
    }
    (working, queued)
}

/// [`count`] for one project alone.
fn count_one(core: &Core, state: &State, project: &ProjectId) -> (usize, usize) {
    let asked = tasks::asked_for_review(&state.reviews);
    let (mut working, mut queued) = (0, 0);
    for (id, status, role, mode) in core.sessions().active(project) {
        if role == Some(ToolRole::Coordinator) || mode == SessionMode::Research {
            continue;
        }
        match status {
            AgentStatus::Queued => queued += 1,
            // Its setup failed: it waits for a retry and runs nothing.
            AgentStatus::Preparing if prepare::failed(state, &id) => {}
            AgentStatus::Idle if role.is_none() || asked.contains(&id) => {}
            _ => working += 1,
        }
    }
    working += state.reserved.get(project).copied().unwrap_or(0);
    for task in state.tasks.iter().filter(|t| &t.project == project) {
        let (wait, work) = task.starting();
        working += work;
        queued += wait;
    }
    (working, queued)
}

/// A place a person's start took while its session is set up; it lets go
/// when dropped, by then the session counts itself (or it failed).
#[derive(Debug)]
pub(crate) struct Reservation {
    core: Core,
    project: ProjectId,
    research: bool,
}

/// Takes a place in `project` for a person's start; `None` if none is free.
pub(crate) fn reserve(core: &Core, project: &ProjectId) -> Option<Reservation> {
    let limit = limit(core);
    let state = core.orchestration_state();
    let mut guard = state.lock();
    if count(core, &guard, project).0 >= limit {
        return None;
    }
    *guard.reserved.entry(project.clone()).or_default() += 1;
    Some(Reservation {
        core: core.clone(),
        project: project.clone(),
        research: false,
    })
}

/// Takes a research place in `project`, or says how many research
/// sessions work there (and the cap) if none is free.
pub(crate) fn reserve_research(
    core: &Core,
    project: &ProjectId,
) -> Result<Reservation, (usize, u32)> {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    // Read under the lock `set_research_limit` saves under.
    let limit = research_limit(core);
    let working = research_count(core, &guard, project);
    if working >= usize::try_from(limit).unwrap_or(usize::MAX) {
        return Err((working, limit));
    }
    *guard.reserved_research.entry(project.clone()).or_default() += 1;
    Ok(Reservation {
        core: core.clone(),
        project: project.clone(),
        research: true,
    })
}

impl Drop for Reservation {
    fn drop(&mut self) {
        {
            let state = self.core.orchestration_state();
            let mut guard = state.lock();
            let reserved = if self.research {
                &mut guard.reserved_research
            } else {
                &mut guard.reserved
            };
            if let Some(n) = reserved.get_mut(&self.project) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    reserved.remove(&self.project);
                }
            }
        }
        // A start that failed frees its place for a waiting worker, or a
        // check before Keep.
        start_queued(&self.core, &self.project);
        if self.research {
            super::checker::start_waiting(&self.core, None);
        }
    }
}

/// Starts queued sessions of `project`, oldest first, while there is room.
/// Each was started by a person, or asked for by the coordinator of a task
/// a person started.
/// None starts while the computer is short of memory or CPU
/// ([`resources::holds_back`]).
pub(crate) fn start_queued(core: &Core, project: &ProjectId) {
    if resources::holds_back(core) {
        return;
    }
    // Work a restart cut off was there first.
    super::restart::go_on_waiting(core, project);
    start(core, project, usize::MAX);
    // The cap is one for the whole app: a place that freed here, or one
    // left over, goes to the other projects next.
    for other in core.sessions().active_projects() {
        if &other != project {
            super::restart::go_on_waiting(core, &other);
            start(core, &other, usize::MAX);
        }
    }
}

/// Starts the oldest queued worker of `project` if there is room: after a
/// shortage of memory or CPU ended, one per sample. Whether one started.
pub(crate) fn start_next_queued(core: &Core, project: &ProjectId) -> bool {
    start(core, project, 1) > 0
}

/// Starts up to `most` queued workers; how many started.
fn start(core: &Core, project: &ProjectId, most: usize) -> usize {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return 0;
    };
    let limit = limit(core);
    let mut started = 0;
    for _ in 0..most {
        // Counted and taken under one lock, so two calls never both take
        // the last place.
        let next = {
            let state = core.orchestration_state();
            let mut guard = state.lock();
            if count(core, &guard, project).0 >= limit {
                return started;
            }
            let oldest = core
                .sessions()
                .active(project)
                .into_iter()
                .filter(|(_, status, ..)| *status == AgentStatus::Queued)
                .map(|(id, ..)| id)
                .find(|id| {
                    !super::after::waits(core, &guard, id)
                        && !prepare::waits_for_disk(core, &mut guard, id)
                });
            let Some(id) = oldest else {
                return started;
            };
            // A worker's worktree is prepared first, which takes the place.
            if prepare::pending(&guard, &id).is_some() {
                if prepare::begin(core, &mut guard, &id).is_none() {
                    return started;
                }
                started += 1;
                continue;
            }
            core.sessions().take_waiting(&id).map(|parts| (id, parts))
        };
        let Some((id, parts)) = next else {
            return started;
        };
        let core = core.clone();
        runtime.spawn(async move {
            // A start that fails shows as the session's failure.
            let _ = agents::start_queued(&core.agents_ctx(), id, parts).await;
        });
        started += 1;
    }
    started
}

#[cfg(test)]
mod tests {
    use super::*;

    fn machine(cpus: u32, gib: u64) -> Option<Machine> {
        Some(Machine {
            cpus,
            memory_total_bytes: gib << 30,
        })
    }

    #[test]
    fn the_default_fits_the_computer() {
        use Computer::{Balanced, Light, Most};
        // Unknown or small: as before.
        assert_eq!(default_limit(Balanced, None), 3);
        assert_eq!(default_limit(Balanced, machine(4, 8)), 3);
        assert_eq!(default_limit(Most, None), 6);
        // Two cores and 4 GiB each, the fewer of the two.
        assert_eq!(default_limit(Balanced, machine(8, 16)), 4);
        let reported = Some(Machine {
            cpus: 8,
            memory_total_bytes: (154 << 30) / 10,
        });
        assert_eq!(default_limit(Balanced, reported), 4);
        assert_eq!(default_limit(Balanced, machine(12, 36)), 6);
        assert_eq!(default_limit(Balanced, machine(16, 16)), 4);
        // Never past the most anyone may set.
        assert_eq!(default_limit(Balanced, machine(32, 128)), MAX_LIMIT);
        assert_eq!(default_limit(Most, machine(12, 36)), MAX_LIMIT);
        assert_eq!(default_limit(Light, machine(32, 128)), 2);
    }
}
