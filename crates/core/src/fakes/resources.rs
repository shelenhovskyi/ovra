//! [`FakeResources`]: load samples a test sets.

#[allow(clippy::wildcard_imports)]
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// A [`ResourceMonitor`](crate::services::ResourceMonitor) that reports
/// what a test set: the machine's load and the usage of each root pid.
#[derive(Debug, Default)]
pub struct FakeResources {
    system: Mutex<crate::protocol::resources::SystemLoad>,
    trees: Mutex<BTreeMap<u32, crate::protocol::resources::Usage>>,
    asked: Mutex<Vec<Vec<u32>>>,
    prompting: Mutex<BTreeMap<u32, Vec<crate::services::Prompting>>>,
    stopped: Mutex<Vec<(u32, u32, String)>>,
    machine: Mutex<Option<crate::services::Machine>>,
}

impl FakeResources {
    /// A computer with `cpus` cores and `gib` GiB of memory; set it before
    /// Ovra first reads it, which it keeps.
    pub fn set_machine(&self, cpus: u32, gib: u64) {
        *lock(&self.machine) = Some(crate::services::Machine {
            cpus,
            memory_total_bytes: gib << 30,
        });
    }

    /// A machine with `total` bytes of memory, `available` of them free,
    /// and its CPU `cpu_percent` busy.
    pub fn set_system(&self, total: u64, available: u64, cpu_percent: u32) {
        let mut system = lock(&self.system);
        system.memory_total_bytes = total;
        system.memory_available_bytes = available;
        system.cpu_percent = cpu_percent;
    }

    /// Swap of `swap_total` bytes with `swap_used` in use, the system's own
    /// memory word, and `simulators` bytes taken by simulators.
    pub fn set_memory(
        &self,
        swap_total: u64,
        swap_used: u64,
        level: Option<crate::protocol::resources::MemoryLevel>,
        simulators: u64,
    ) {
        let mut system = lock(&self.system);
        system.swap_total_bytes = swap_total;
        system.swap_used_bytes = swap_used;
        system.memory_level = level;
        system.simulators_bytes = simulators;
    }

    /// The tree rooted at `pid` takes `usage`.
    pub fn set_tree(&self, pid: u32, usage: crate::protocol::resources::Usage) {
        lock(&self.trees).insert(pid, usage);
    }

    /// The tree rooted at `root` runs `name` as `pid`, using `cpu_percent`.
    pub fn set_prompting(&self, root: u32, pid: u32, name: &str, cpu_percent: u32) {
        let mut prompting = lock(&self.prompting);
        let list = prompting.entry(root).or_default();
        list.retain(|p| p.pid != pid);
        list.push(crate::services::Prompting {
            pid,
            name: name.to_owned(),
            cpu_percent,
        });
    }

    /// Each process stopped so far: its root, pid and name.
    pub fn stopped(&self) -> Vec<(u32, u32, String)> {
        lock(&self.stopped).clone()
    }

    /// The roots of every sample so far.
    pub fn asked(&self) -> Vec<Vec<u32>> {
        lock(&self.asked).clone()
    }
}

impl crate::services::ResourceMonitor for FakeResources {
    fn sample(&self, roots: &[u32]) -> crate::services::ResourceSample {
        lock(&self.asked).push(roots.to_vec());
        let trees = lock(&self.trees);
        let prompting = lock(&self.prompting);
        crate::services::ResourceSample {
            system: *lock(&self.system),
            trees: roots.iter().map(|pid| trees.get(pid).copied()).collect(),
            prompting: roots
                .iter()
                .map(|pid| prompting.get(pid).cloned().unwrap_or_default())
                .collect(),
        }
    }

    fn stop(&self, root: u32, pid: u32, name: &str) -> bool {
        let mut prompting = lock(&self.prompting);
        let Some(list) = prompting.get_mut(&root) else {
            return false;
        };
        let before = list.len();
        list.retain(|p| !(p.pid == pid && p.name == name));
        let stopped = list.len() < before;
        if stopped {
            lock(&self.stopped).push((root, pid, name.to_owned()));
        }
        stopped
    }

    fn machine(&self) -> Option<crate::services::Machine> {
        *lock(&self.machine)
    }
}
