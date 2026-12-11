use crate::fakes::wait;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use tokio::sync::broadcast;

use super::{CPU_WINDOW, GIB, Thresholds, judge};
use crate::Core;
use crate::fakes::{FakeResources, MemoryProjects, MemoryWorktrees, ScriptedAgent, Step, fake_pid};
use crate::protocol::agents::{AgentStatus, AgentsEvent, SessionId};
use crate::protocol::projects::ProjectId;
use crate::protocol::resources::{Pressure, ResourcesEvent, SessionResources, SystemLoad, Usage};
use crate::protocol::team::Computer;
use crate::protocol::{Event, Request, Response};
use crate::services::{ToolCaller, ToolRole};

const ROOT: &str = crate::test_path!("/work/a");

fn system(total_gib: u64, available_mib: u64) -> SystemLoad {
    SystemLoad {
        memory_total_bytes: total_gib * GIB,
        memory_available_bytes: available_mib << 20,
        ..SystemLoad::default()
    }
}

fn cpu(samples: &[u32]) -> VecDeque<u32> {
    samples.iter().copied().collect()
}

fn balanced() -> Thresholds {
    Thresholds::of(Computer::Balanced)
}

#[test]
fn memory_pressure_starts_low_and_ends_higher() {
    let calm = cpu(&[]);
    // 16 GiB: starts below 1.6 GiB (10 %), ends above 2.4 GiB (15 %).
    assert_eq!(judge(None, &system(16, 1700), &calm, balanced()), None);
    let low = judge(None, &system(16, 1500), &calm, balanced());
    assert_eq!(low, Some(Pressure::LowMemory));
    assert_eq!(judge(low, &system(16, 2000), &calm, balanced()), low);
    assert_eq!(judge(low, &system(16, 2500), &calm, balanced()), None);
    // 4 GiB: the 1 GiB floor and the 1.5 GiB end matter more.
    assert_eq!(judge(None, &system(4, 900), &calm, balanced()), low);
    assert_eq!(judge(low, &system(4, 1400), &calm, balanced()), low);
    assert_eq!(judge(low, &system(4, 1600), &calm, balanced()), None);
    // A machine that could not tell its memory is never short of it.
    assert_eq!(judge(None, &SystemLoad::default(), &calm, balanced()), None);
}

#[test]
fn a_running_simulator_counts_at_its_full_size() {
    let calm = cpu(&[]);
    // 24 GiB with 5 GiB free: enough, until two simulators that read
    // 4 GiB together will take 12.
    let with = |simulators, simulators_gib: u64| SystemLoad {
        simulators,
        simulators_bytes: simulators_gib * GIB,
        ..system(24, 5 << 10)
    };
    assert_eq!(judge(None, &with(0, 0), &calm, balanced()), None);
    assert_eq!(
        judge(None, &with(2, 4), &calm, balanced()),
        Some(Pressure::LowMemory)
    );
    // Simulators past their share are already out of the free memory.
    assert_eq!(judge(None, &with(2, 14), &calm, balanced()), None);
    // It ends on the same room: 2.4 GiB starts it, 3.6 GiB ends it.
    let low = Some(Pressure::LowMemory);
    assert_eq!(judge(low, &with(2, 10), &calm, balanced()), low);
    assert_eq!(judge(low, &with(2, 12), &calm, balanced()), None);
}

#[test]
fn cpu_pressure_needs_thirty_busy_seconds() {
    let memory = system(16, 8000);
    let busy = |n: usize, at: u32| cpu(&vec![at; n]);
    assert_eq!(
        judge(None, &memory, &busy(CPU_WINDOW - 1, 100), balanced()),
        None
    );
    let held = judge(None, &memory, &busy(CPU_WINDOW, 90), balanced());
    assert_eq!(held, Some(Pressure::BusyCpu));
    assert_eq!(
        judge(held, &memory, &busy(CPU_WINDOW, 76), balanced()),
        held
    );
    assert_eq!(
        judge(held, &memory, &busy(CPU_WINDOW, 74), balanced()),
        None
    );
    assert_eq!(
        judge(None, &memory, &busy(CPU_WINDOW, 89), balanced()),
        None
    );
    // Low memory says more than a busy CPU.
    let both = judge(None, &system(16, 500), &busy(CPU_WINDOW, 100), balanced());
    assert_eq!(both, Some(Pressure::LowMemory));
}

#[test]
fn computer_levels_wait_earlier_or_later() {
    let calm = cpu(&[]);
    let at = Thresholds::of;
    // 16 GiB, 3 GiB free (about 19 %): Light waits, Balanced and Most do not.
    let free = system(16, 3000);
    assert_eq!(
        judge(None, &free, &calm, at(Computer::Light)),
        Some(Pressure::LowMemory)
    );
    assert_eq!(judge(None, &free, &calm, at(Computer::Balanced)), None);
    // 1.3 GiB free (about 8 %): Balanced waits, Most does not.
    let tight = system(16, 1300);
    assert_eq!(
        judge(None, &tight, &calm, at(Computer::Balanced)),
        Some(Pressure::LowMemory)
    );
    assert_eq!(judge(None, &tight, &calm, at(Computer::Most)), None);
    // The 1 GiB floor holds at every level.
    let low = Some(Pressure::LowMemory);
    assert_eq!(
        judge(None, &system(16, 900), &calm, at(Computer::Most)),
        low
    );
    // A pressure under Most ends at 10 %, not 15 %.
    assert_eq!(
        judge(low, &system(16, 1700), &calm, at(Computer::Most)),
        None
    );
    assert_eq!(
        judge(low, &system(16, 1700), &calm, at(Computer::Balanced)),
        low
    );

    let memory = system(16, 12_000);
    let busy = |at: u32| cpu(&[at; CPU_WINDOW]);
    let held = Some(Pressure::BusyCpu);
    assert_eq!(judge(None, &memory, &busy(60), at(Computer::Light)), held);
    assert_eq!(judge(held, &memory, &busy(50), at(Computer::Light)), held);
    assert_eq!(judge(held, &memory, &busy(44), at(Computer::Light)), None);
    assert_eq!(judge(None, &memory, &busy(92), at(Computer::Most)), None);
    assert_eq!(judge(None, &memory, &busy(95), at(Computer::Most)), held);
    assert_eq!(judge(held, &memory, &busy(80), at(Computer::Most)), None);
}

async fn ok(core: &Core, json: serde_json::Value) -> Response {
    let request: Request = serde_json::from_value(json).unwrap_or_else(|e| panic!("{e}"));
    core.handle(request)
        .await
        .unwrap_or_else(|e| panic!("request failed: {e}"))
}

/// The next sample of `p1`.
async fn sample(rx: &mut broadcast::Receiver<Event>) -> (Option<Pressure>, Vec<SessionResources>) {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Resources(ResourcesEvent::Sample {
                project,
                pressure,
                sessions,
                ..
            })) if project == ProjectId("p1".into()) => return (pressure, sessions),
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

async fn until(rx: &mut broadcast::Receiver<Event>, session: &str, want: AgentStatus) {
    loop {
        match Core::next_event(rx).await {
            Some(Event::Agents(AgentsEvent::Status {
                session: s, status, ..
            })) if s.0 == session && status == want => return,
            Some(_) => {}
            None => panic!("core closed"),
        }
    }
}

fn status(core: &Core, session: &str) -> AgentStatus {
    core.sessions()
        .find(&SessionId(session.into()), |s| s.status().clone())
        .unwrap_or_else(|e| panic!("{e}"))
}

async fn core_with(resources: Arc<FakeResources>) -> Core {
    core_running(resources, vec![Step::Say("on it")]).await
}

async fn core_running(resources: Arc<FakeResources>, steps: Vec<Step>) -> Core {
    let worktrees = Arc::new(MemoryWorktrees::default());
    worktrees.put(ROOT, "a.rs", "one\n");
    let core = Core::builder("test")
        .projects(Arc::new(MemoryProjects::default()))
        .agents(Arc::new(ScriptedAgent::new(vec![steps])))
        .worktrees(worktrees)
        .worktrees_dir(PathBuf::from(crate::test_path!("/data/worktrees")))
        .resources(resources)
        .build();
    ok(
        &core,
        json!({"method": "projects.add", "params": {"root": ROOT}}),
    )
    .await;
    core
}

#[tokio::test(start_paused = true)]
async fn running_sessions_are_sampled_and_sampling_stops_with_them() {
    let resources = Arc::new(FakeResources::default());
    resources.set_system(16 * GIB, 8 * GIB, 20);
    let agent = Usage {
        memory_bytes: 400 << 20,
        cpu_percent: 35,
        processes: 4,
    };
    resources.set_tree(fake_pid(&SessionId("s1".into())), agent);
    let core = core_with(resources.clone()).await;
    assert!(
        resources.asked().is_empty(),
        "nothing runs, nothing sampled"
    );
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "fix it"}}),
    )
    .await;
    // The first sample may come before the agent reported its process.
    let sessions = loop {
        let (pressure, sessions) = sample(&mut rx).await;
        assert_eq!(pressure, None);
        if sessions.iter().any(|s| s.agent.is_some()) {
            break sessions;
        }
    };
    assert_eq!(
        sessions,
        [SessionResources {
            session: SessionId("s1".into()),
            agent: Some(agent),
            servers: None,
            browser: None,
        }]
    );

    ok(
        &core,
        json!({"method": "agents.stop", "params": {"session": "s1"}}),
    )
    .await;
    // A last, empty sample clears the project's lines.
    loop {
        let (pressure, sessions) = sample(&mut rx).await;
        if sessions.is_empty() {
            assert_eq!(pressure, None);
            break;
        }
    }
    wait::until_async("sampling stopped", async || {
        let stopped = !super::sampling(&core);
        if !stopped {
            tokio::time::advance(super::INTERVAL).await;
        }
        stopped
    })
    .await;
    let asked = resources.asked().len();
    for _ in 0..5 {
        tokio::time::advance(super::INTERVAL).await;
        wait::settle().await;
    }
    assert_eq!(resources.asked().len(), asked, "no session, no samples");
}

#[tokio::test(start_paused = true)]
async fn workers_wait_while_memory_is_low_and_then_start_one_at_a_time() {
    let resources = Arc::new(FakeResources::default());
    resources.set_system(16 * GIB, GIB / 2, 10);
    let core = core_with(resources.clone()).await;
    let mut rx = core.subscribe();
    let task = ok(
        &core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "split the work",
            "limits": {"max_workers": 3, "budget_micro_usd": 1_000_000}}}),
    )
    .await;
    assert!(matches!(task, Response::Orchestration(_)));
    assert_eq!(sample(&mut rx).await.0, Some(Pressure::LowMemory));

    // A free place, but no memory: both wait.
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    for name in ["one", "two"] {
        let worker = core.spawn_agent(&boss, name, "x", false).await;
        assert!(worker.is_ok(), "{worker:?}");
    }
    assert_eq!(status(&core, "s2"), AgentStatus::Queued);
    assert_eq!(status(&core, "s3"), AgentStatus::Queued);
    assert_eq!(sample(&mut rx).await.0, Some(Pressure::LowMemory));
    assert_eq!(status(&core, "s2"), AgentStatus::Queued);

    // Memory is back: the oldest starts with this sample, the next with
    // the one after.
    resources.set_system(16 * GIB, 8 * GIB, 10);
    assert_eq!(sample(&mut rx).await.0, None);
    until(&mut rx, "s2", AgentStatus::Idle).await;
    assert_eq!(status(&core, "s3"), AgentStatus::Queued);
    assert_eq!(sample(&mut rx).await.0, None);
    until(&mut rx, "s3", AgentStatus::Idle).await;
}

#[tokio::test(start_paused = true)]
async fn after_a_shortage_a_worker_waiting_only_for_a_place_does_not_slow_the_rest() {
    let resources = Arc::new(FakeResources::default());
    resources.set_system(16 * GIB, GIB / 2, 10);
    let core = core_with(resources.clone()).await;
    ok(
        &core,
        json!({"method": "agents.set_limit", "params": {"limit": 3}}),
    )
    .await;
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "orchestration.start", "params": {
            "project": "p1", "prompt": "split the work",
            "limits": {"max_workers": 4, "budget_micro_usd": 1_000_000}}}),
    )
    .await;
    assert_eq!(sample(&mut rx).await.0, Some(Pressure::LowMemory));
    let boss = ToolCaller {
        session: SessionId("s1".into()),
        project: ProjectId("p1".into()),
        role: ToolRole::Coordinator,
    };
    for name in ["one", "two", "three", "four"] {
        assert!(core.spawn_agent(&boss, name, "x", false).await.is_ok());
    }
    resources.set_system(16 * GIB, 8 * GIB, 10);
    for worker in ["s2", "s3", "s4"] {
        until(&mut rx, worker, AgentStatus::Idle).await;
    }
    // The fourth waits for a place now, not for memory: the ramp ends.
    for _ in 0..3 {
        sample(&mut rx).await;
    }
    assert!(!super::holds_back(&core));
    assert_eq!(status(&core, "s5"), AgentStatus::Queued);
}

/// An editor that waits for keys under a working agent is stopped, and
/// the person and the agent both learn why (`docs/specs/stuck-commands.md`).
#[tokio::test(start_paused = true)]
async fn an_editor_waiting_under_a_working_agent_is_stopped() {
    use crate::protocol::agents::AgentMessage;
    let resources = Arc::new(FakeResources::default());
    resources.set_system(16 * GIB, 8 * GIB, 10);
    let session = SessionId("s1".into());
    let pid = fake_pid(&session);
    resources.set_prompting(pid, 7, "vim", 0);
    let core = core_running(resources.clone(), vec![Step::Wait(120_000)]).await;
    let mut rx = core.subscribe();
    ok(
        &core,
        json!({"method": "agents.start", "params": {
            "project": "p1", "agent": "claude", "mode": "direct", "prompt": "commit it"}}),
    )
    .await;
    until(&mut rx, "s1", AgentStatus::Working).await;
    // Each sample moves the clock on to the next one.
    let start = tokio::time::Instant::now();
    let stopped = loop {
        match Core::next_event(&mut rx).await {
            Some(Event::Resources(ResourcesEvent::Sample { .. })) => {
                assert!(
                    start.elapsed() < super::prompting::WAITS * 2,
                    "never stopped"
                );
                tokio::time::advance(super::INTERVAL).await;
            }
            Some(Event::Agents(AgentsEvent::Message {
                message: AgentMessage::CommandStopped { program, seconds },
                ..
            })) => break (program, seconds),
            Some(_) => {}
            None => panic!("core closed"),
        }
    };
    assert!(start.elapsed() >= super::prompting::WAITS);
    assert_eq!(resources.stopped(), [(pid, 7, "vim".to_owned())]);
    // The paused clock may also jump ahead by itself while a sample waits
    // on its blocking read: one interval more is the same answer.
    let limit = (super::prompting::WAITS + super::INTERVAL).as_secs();
    assert_eq!(stopped.0, "vim");
    assert!((20..=limit).contains(&u64::from(stopped.1)), "{stopped:?}");
    let host = crate::agents::AgentHost::new(
        session,
        ProjectId("p1".into()),
        core.inner_sessions(),
        core.sink(),
    );
    let note = host.after_tool().expect("a note for the agent");
    assert!(note.contains("Ovra stopped vim"), "{note}");
    assert_eq!(host.after_tool(), None, "told once");
    assert_eq!(
        status(&core, "s1"),
        AgentStatus::Working,
        "the agent goes on"
    );
}

#[test]
fn the_systems_own_word_and_growing_swap_say_memory_is_short() {
    use super::system_short;
    use crate::protocol::resources::MemoryLevel;
    let with = |level: Option<MemoryLevel>, swap_used_gib: u64| SystemLoad {
        swap_total_bytes: 20 * GIB,
        swap_used_bytes: swap_used_gib * GIB,
        memory_level: level,
        ..system(24, 6000)
    };
    let at = Thresholds::of;
    let quiet = VecDeque::new();
    // macOS says warn: Light and Balanced wait, Most waits only at critical.
    let warn = with(Some(MemoryLevel::Warn), 0);
    assert!(system_short(&warn, &quiet, at(Computer::Balanced)));
    assert!(!system_short(&warn, &quiet, at(Computer::Most)));
    let critical = with(Some(MemoryLevel::Critical), 0);
    assert!(system_short(&critical, &quiet, at(Computer::Most)));
    assert!(!system_short(
        &with(Some(MemoryLevel::Normal), 0),
        &quiet,
        at(Computer::Light)
    ));
    // 19 GiB of 20 in swap, but old swap the system has not needed back:
    // not short. The same swap still growing: short.
    let full = with(None, 19);
    let still: VecDeque<u64> = [19 * GIB; 5].into_iter().collect();
    assert!(!system_short(&full, &still, at(Computer::Balanced)));
    let growing: VecDeque<u64> = [18 * GIB, 18 * GIB + GIB / 2].into_iter().collect();
    assert!(system_short(&full, &growing, at(Computer::Balanced)));
    // Growing swap under the level's share is fine.
    let some: VecDeque<u64> = [GIB, 2 * GIB].into_iter().collect();
    assert!(!system_short(&with(None, 3), &some, at(Computer::Balanced)));
    assert!(system_short(
        &with(None, 6),
        &[5 * GIB].into_iter().collect(),
        at(Computer::Light)
    ));
    // No swap at all says nothing.
    assert!(!system_short(
        &system(24, 6000),
        &growing,
        at(Computer::Light)
    ));
}
