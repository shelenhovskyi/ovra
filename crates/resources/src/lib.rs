//! Memory and CPU of process trees and of the computer, through `sysinfo`
//! (`docs/specs/agent-resources.md`). Implements
//! [`ResourceMonitor`](ovra_core::services::ResourceMonitor).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use ovra_core::no_prompts::PROMPT_PROGRAMS;
use ovra_core::protocol::resources::{MemoryLevel, SystemLoad, Usage};
use ovra_core::services::{Machine, Prompting, ResourceMonitor, ResourceSample};
use sysinfo::{MemoryRefreshKind, Pid, ProcessRefreshKind, ProcessesToUpdate, System};

/// Samples with one `System` kept between calls: CPU use is measured
/// against the previous call.
#[derive(Debug)]
pub struct SysResources {
    system: Mutex<System>,
}

impl SysResources {
    pub fn new() -> Self {
        Self {
            system: Mutex::new(System::new()),
        }
    }
}

impl Default for SysResources {
    fn default() -> Self {
        Self::new()
    }
}

impl ResourceMonitor for SysResources {
    fn sample(&self, roots: &[u32]) -> ResourceSample {
        let mut system = self.system.lock().unwrap_or_else(PoisonError::into_inner);
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram().with_swap());
        system.refresh_cpu_usage();
        // Threads are listed as processes on Linux; they share their
        // process's memory, so they are left out.
        let kind = ProcessRefreshKind::nothing()
            .with_memory()
            .with_cpu()
            .without_tasks();
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        let processes: Vec<Proc> = system
            .processes()
            .values()
            .filter(|p| p.thread_kind().is_none())
            .map(|p| Proc {
                pid: p.pid().as_u32(),
                parent: p.parent().map(Pid::as_u32),
                memory: p.memory(),
                cpu: p.cpu_usage(),
                prompt: prompt_program(&p.name().to_string_lossy()),
                device: is_device_root(&p.name().to_string_lossy()),
                simulator: p.name() == "launchd_sim",
            })
            .collect();
        ResourceSample {
            system: SystemLoad {
                memory_total_bytes: system.total_memory(),
                memory_available_bytes: available(&system),
                cpu_percent: percent(system.global_cpu_usage()),
                swap_total_bytes: system.total_swap(),
                swap_used_bytes: system.used_swap(),
                memory_level: memory_level(),
                simulators_bytes: devices_memory(&processes),
                simulators: simulators(&processes),
            },
            trees: trees(&processes, roots),
            prompting: prompting(&processes, roots),
        }
    }

    fn stop(&self, root: u32, pid: u32, name: &str) -> bool {
        // Never the agent itself, whatever it is called.
        if pid == root {
            return false;
        }
        let mut system = self.system.lock().unwrap_or_else(PoisonError::into_inner);
        let kind = ProcessRefreshKind::nothing().without_tasks();
        // Still under `root`, through its parents, each read fresh.
        let mut at = Pid::from_u32(pid);
        let mut under = false;
        for _ in 0..64 {
            system.refresh_processes_specifics(ProcessesToUpdate::Some(&[at]), true, kind);
            let Some(parent) = system.process(at).and_then(sysinfo::Process::parent) else {
                break;
            };
            if parent.as_u32() == root {
                under = true;
                break;
            }
            if parent == at {
                break;
            }
            at = parent;
        }
        let Some(process) = system.process(Pid::from_u32(pid)) else {
            return false;
        };
        if !under || prompt_program(&process.name().to_string_lossy()) != Some(name) {
            return false;
        }
        // Nobody typed anything into it, so there is nothing to save: a
        // kill, so that one that ignores a polite signal ends too.
        process.kill()
    }

    fn machine(&self) -> Option<Machine> {
        let cpus = std::thread::available_parallelism().ok()?.get();
        let mut system = self.system.lock().unwrap_or_else(PoisonError::into_inner);
        system.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        let memory_total_bytes = system.total_memory();
        (memory_total_bytes > 0).then(|| Machine {
            cpus: u32::try_from(cpus).unwrap_or(u32::MAX),
            memory_total_bytes,
        })
    }
}

/// Memory that can be given to programs without swapping. On macOS
/// `sysinfo` counts active pages as available, so a Mac swapping hard with
/// a full compressor still reads a third free; what is not used (wired,
/// app memory and the compressor) is the honest figure there.
#[cfg(target_os = "macos")]
fn available(system: &System) -> u64 {
    system.total_memory().saturating_sub(system.used_memory())
}

#[cfg(not(target_os = "macos"))]
fn available(system: &System) -> u64 {
    system.available_memory()
}

/// `name` as listed in [`PROMPT_PROGRAMS`], without `.exe`; `None` for
/// any other program.
fn prompt_program(name: &str) -> Option<&'static str> {
    let name = name.strip_suffix(".exe").unwrap_or(name);
    PROMPT_PROGRAMS.iter().copied().find(|p| *p == name)
}

/// The prompt programs in each root's tree, root included.
fn prompting(processes: &[Proc], roots: &[u32]) -> Vec<Vec<Prompting>> {
    let by_pid: BTreeMap<u32, &Proc> = processes.iter().map(|p| (p.pid, p)).collect();
    let children = children(processes);
    roots
        .iter()
        .map(|root| {
            descendants(&children, *root)
                .into_iter()
                .filter_map(|pid| by_pid.get(&pid))
                .filter_map(|p| {
                    Some(Prompting {
                        pid: p.pid,
                        name: p.prompt?.to_owned(),
                        cpu_percent: percent(p.cpu),
                    })
                })
                .collect()
        })
        .collect()
}

fn children(processes: &[Proc]) -> BTreeMap<u32, Vec<u32>> {
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for p in processes {
        if let Some(parent) = p.parent.filter(|&parent| parent != p.pid) {
            children.entry(parent).or_default().push(p.pid);
        }
    }
    children
}

/// `root` and every process under it, each once.
fn descendants(children: &BTreeMap<u32, Vec<u32>>, root: u32) -> BTreeSet<u32> {
    let mut seen = BTreeSet::new();
    let mut next = vec![root];
    while let Some(pid) = next.pop() {
        if seen.insert(pid) {
            next.extend(children.get(&pid).into_iter().flatten());
        }
    }
    seen
}

/// Whether a process with this name is the root of a running simulator
/// or emulator: `launchd_sim` for each booted iOS simulator, the Android
/// emulator's `qemu-system-*`.
fn is_device_root(name: &str) -> bool {
    name == "launchd_sim" || name.starts_with("qemu-system-")
}

/// Booted iOS simulators, one `launchd_sim` each. Emulators are left out:
/// on Linux `qemu-system-*` is as often a small VM as an Android emulator.
fn simulators(processes: &[Proc]) -> u32 {
    let n = processes.iter().filter(|p| p.simulator).count();
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Resident memory of every simulator and emulator tree, each process once.
fn devices_memory(processes: &[Proc]) -> u64 {
    let children = children(processes);
    let mut seen = BTreeSet::new();
    for p in processes.iter().filter(|p| p.device) {
        seen.extend(descendants(&children, p.pid));
    }
    processes
        .iter()
        .filter(|p| seen.contains(&p.pid))
        .fold(0_u64, |sum, p| sum.saturating_add(p.memory))
}

/// macOS's own word on memory (`kern.memorystatus_vm_pressure_level`: 1
/// normal, 2 warn, 4 critical).
#[cfg(target_os = "macos")]
fn memory_level() -> Option<MemoryLevel> {
    // A tool every Mac has, so no unsafe call into the system is needed.
    let out = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "kern.memorystatus_vm_pressure_level"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    level_of(String::from_utf8_lossy(&out.stdout).trim().parse().ok()?)
}

/// Other systems have no such word; free memory and swap say it there.
#[cfg(not(target_os = "macos"))]
fn memory_level() -> Option<MemoryLevel> {
    None
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn level_of(raw: i32) -> Option<MemoryLevel> {
    match raw {
        1 => Some(MemoryLevel::Normal),
        2 => Some(MemoryLevel::Warn),
        4 => Some(MemoryLevel::Critical),
        _ => None,
    }
}

/// One process as sampled.
#[derive(Debug, Clone, Copy)]
struct Proc {
    pid: u32,
    parent: Option<u32>,
    memory: u64,
    /// 100 is one core.
    cpu: f32,
    /// Which of [`PROMPT_PROGRAMS`] it runs, if any.
    prompt: Option<&'static str>,
    /// It is the root of a simulator or emulator.
    device: bool,
    /// It is the root of an iOS simulator.
    simulator: bool,
}

/// The usage of each root's tree: the root and every descendant; `None`
/// for a root that is not running.
fn trees(processes: &[Proc], roots: &[u32]) -> Vec<Option<Usage>> {
    let by_pid: BTreeMap<u32, &Proc> = processes.iter().map(|p| (p.pid, p)).collect();
    let children = children(processes);
    roots
        .iter()
        .map(|root| {
            by_pid.get(root)?;
            let seen = descendants(&children, *root);
            let (mut memory, mut cpu) = (0_u64, 0_f32);
            for p in seen.iter().filter_map(|pid| by_pid.get(pid)) {
                memory = memory.saturating_add(p.memory);
                cpu += p.cpu;
            }
            Some(Usage {
                memory_bytes: memory,
                cpu_percent: percent(cpu),
                processes: u32::try_from(seen.len()).unwrap_or(u32::MAX),
            })
        })
        .collect()
}

/// A share as a whole percent; nothing measured yet counts as 0.
fn percent(value: f32) -> u32 {
    if value.is_finite() && value > 0.0 {
        // In range: a few thousand percent at most (100 per core).
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let rounded = value.round().min(u32::MAX as f32) as u32;
        rounded
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proc(pid: u32, parent: Option<u32>, memory: u64, cpu: f32) -> Proc {
        Proc {
            pid,
            parent,
            memory,
            cpu,
            prompt: None,
            device: false,
            simulator: false,
        }
    }

    #[test]
    fn the_machine_has_cores_and_memory() {
        let machine = SysResources::new().machine().expect("a size");
        assert!(machine.cpus >= 1 && machine.memory_total_bytes > 0);
    }

    #[test]
    fn simulators_are_counted_whole_and_once() {
        let device = |pid, parent| Proc {
            device: true,
            ..proc(pid, Some(parent), 100, 0.0)
        };
        let processes = [
            proc(1, None, 5, 0.0),
            device(10, 1),
            proc(11, Some(10), 40, 0.0),
            proc(12, Some(11), 7, 0.0),
            // A second simulator, and one inside the first counts once.
            device(20, 1),
            device(13, 10),
            proc(30, Some(1), 900, 0.0),
        ];
        assert_eq!(devices_memory(&processes), 100 + 40 + 7 + 100 + 100);
        let simulator = Proc {
            simulator: true,
            ..device(40, 1)
        };
        assert_eq!(simulators(&[simulator, device(50, 1)]), 1);
        assert!(is_device_root("launchd_sim"));
        assert!(is_device_root("qemu-system-aarch64"));
        assert!(!is_device_root("Simulator"));
    }

    #[test]
    fn the_systems_memory_words_are_read() {
        assert_eq!(level_of(1), Some(MemoryLevel::Normal));
        assert_eq!(level_of(2), Some(MemoryLevel::Warn));
        assert_eq!(level_of(4), Some(MemoryLevel::Critical));
        assert_eq!(level_of(0), None);
    }

    #[test]
    fn a_trees_editors_are_found_by_name() {
        assert_eq!(prompt_program("vim"), Some("vim"));
        assert_eq!(prompt_program("nano.exe"), Some("nano"));
        assert_eq!(prompt_program("cargo"), None);
        let named = |pid, parent, cpu, name| Proc {
            prompt: prompt_program(name),
            ..proc(pid, Some(parent), 1, cpu)
        };
        let processes = [
            proc(100, Some(1), 1, 0.0),
            named(101, 100, 0.0, "git"),
            named(102, 101, 0.4, "vim"),
            // Someone else's editor.
            named(200, 1, 0.0, "vim"),
        ];
        let at = |pid, name: &str, cpu_percent| Prompting {
            pid,
            name: name.to_owned(),
            cpu_percent,
        };
        assert_eq!(
            prompting(&processes, &[100, 404]),
            [vec![at(102, "vim", 0)], Vec::new()]
        );
    }

    #[test]
    fn only_a_prompt_program_under_the_root_is_stopped() {
        let monitor = SysResources::new();
        let me = std::process::id();
        // Never the root; this test process is no editor, and pid 1 is not
        // under it.
        assert!(!monitor.stop(me, me, "vim"));
        assert!(!monitor.stop(me, me, "cargo"));
        assert!(!monitor.stop(me, 1, "vim"));
        assert!(!monitor.stop(me, u32::MAX, "vim"));
    }

    #[test]
    fn a_tree_is_its_root_and_every_descendant() {
        let processes = [
            proc(1, None, 10, 0.0),
            // The agent, a command it runs and that command's child.
            proc(100, Some(1), 300, 20.4),
            proc(101, Some(100), 50, 80.0),
            proc(102, Some(101), 5, 0.0),
            // Someone else's.
            proc(200, Some(1), 999, 99.0),
            // A loop in the parents does not hang.
            proc(300, Some(301), 1, 0.0),
            proc(301, Some(300), 1, 0.0),
        ];
        let usage = trees(&processes, &[100, 101, 404, 300]);
        let at = |memory_bytes, cpu_percent, processes| {
            Some(Usage {
                memory_bytes,
                cpu_percent,
                processes,
            })
        };
        assert_eq!(usage, [at(355, 100, 3), at(55, 80, 2), None, at(2, 0, 2)]);
    }

    #[test]
    fn percents_round_and_never_go_below_zero() {
        assert_eq!(percent(12.5), 13);
        assert_eq!(percent(-1.0), 0);
        assert_eq!(percent(f32::NAN), 0);
        assert_eq!(percent(250.2), 250);
    }

    #[test]
    fn this_process_is_found_with_its_memory() {
        let monitor = SysResources::new();
        let me = std::process::id();
        let sample = monitor.sample(&[me, u32::MAX]);
        assert!(sample.system.memory_total_bytes > 0);
        assert!(sample.system.memory_available_bytes <= sample.system.memory_total_bytes);
        let [Some(mine), None] = sample.trees[..] else {
            panic!("unexpected {:?}", sample.trees);
        };
        assert_eq!(sample.prompting, [Vec::new(), Vec::new()]);
        assert!(mine.memory_bytes > 0);
        assert!(mine.processes >= 1);
    }
}
