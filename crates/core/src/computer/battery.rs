//! "On battery: at most N agents at once" (`docs/specs/computer-limits.md`):
//! while the person has it on, the core reads the [`PowerSource`] once a
//! minute. On battery, new agents start only below the lower number and,
//! unless the person lets them run, new builds wait; running work goes on.
//! Back on mains power, what waited starts.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::Core;
use crate::core::WeakCore;
use crate::services::PowerSource;

/// How often the power source is read while the setting is on.
const POLL: Duration = Duration::from_secs(60);

#[derive(Debug, Default)]
pub(crate) struct Battery {
    source: Option<Arc<dyn PowerSource>>,
    /// The last reading; only kept while the setting is on.
    on_battery: AtomicBool,
    /// Wakes the loop for a reading now: the setting was turned on.
    now: Arc<tokio::sync::Notify>,
    started: AtomicBool,
}

impl Battery {
    pub(crate) fn new(source: Option<Arc<dyn PowerSource>>) -> Self {
        Self {
            source,
            ..Self::default()
        }
    }
}

/// The person's agents on battery, when the setting is on.
fn setting(core: &Core) -> Option<(u32, bool)> {
    let s = core.project_store().agent_settings().ok()?;
    s.battery_agents.map(|n| (n, !s.battery_builds_run))
}

/// Whether the battery limits apply now: the setting is on and the last
/// reading said battery.
fn applies(core: &Core) -> Option<(u32, bool)> {
    if !core.battery().on_battery.load(Ordering::SeqCst) {
        return None;
    }
    setting(core)
}

/// The agents' cap: `chosen`, or fewer while on battery.
pub(crate) fn agents(core: &Core, chosen: usize) -> usize {
    match applies(core) {
        Some((n, _)) => chosen.min(usize::try_from(n).unwrap_or(usize::MAX)),
        None => chosen,
    }
}

/// Whether new builds wait for mains power now.
pub(crate) fn builds_wait(core: &Core) -> bool {
    applies(core).is_some_and(|(_, wait)| wait)
}

/// Starts the loop that reads the power source, when one is wired.
pub(crate) fn start(core: &Core) {
    let battery = core.battery();
    if battery.source.is_none() {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    if battery.started.swap(true, Ordering::SeqCst) {
        return;
    }
    runtime.spawn(run(core.downgrade()));
}

/// The setting changed: read the power source now.
pub(crate) fn setting_changed(core: &Core) {
    core.battery().now.notify_one();
}

async fn run(weak: WeakCore) {
    loop {
        let Some(core) = weak.upgrade() else {
            return;
        };
        read(&core).await;
        let now = core.battery().now.clone();
        // The core is not held while waiting, so it can end.
        drop(core);
        let _ = tokio::time::timeout(POLL, now.notified()).await;
    }
}

/// One reading, while the setting is on; a change acts on it.
async fn read(core: &Core) {
    let battery = core.battery();
    let Some(source) = battery.source.clone() else {
        return;
    };
    let now = if setting(core).is_some() {
        tokio::task::spawn_blocking(move || source.on_battery())
            .await
            .unwrap_or(false)
    } else {
        false
    };
    if battery.on_battery.swap(now, Ordering::SeqCst) != now && !now {
        back_on_power(core);
    }
}

/// What waited for the lower cap or for power starts.
fn back_on_power(core: &Core) {
    for project in core.project_store().list().unwrap_or_default() {
        crate::orchestration::start_queued(core, &project.id);
    }
    crate::places::freed(core);
}

#[cfg(test)]
mod tests;
