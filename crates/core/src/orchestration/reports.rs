//! When the Coordinator's reports reach the person: More settings'
//! Reports and Quiet hours (`docs/specs/coordinator-setup.md` section 6).

use super::{coordinator, lead};
use crate::Core;
use crate::protocol::coordinator::{Outcome, ReportItem, Said};
use crate::protocol::projects::ProjectId;
use crate::protocol::team::{More, Reports};
use crate::schedules::time;

/// When a day's report comes without quiet hours, in the person's zone.
const DAILY_AT: &str = "09:00";

fn more(core: &Core, project: &ProjectId) -> More {
    core.project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.more.get(project).cloned())
        .unwrap_or_default()
}

/// Whether `project`'s quiet hours hold at `at_ms`.
fn quiet_at(more: &More, at_ms: u64) -> bool {
    match (&more.quiet, &more.time_zone) {
        (Some(q), Some(zone)) => time::within(&q.from, &q.to, zone, at_ms),
        _ => false,
    }
}

impl Core {
    /// Whether `project`'s quiet hours (More settings) hold now: questions
    /// that can wait reach no phone.
    pub fn quiet_hours(&self, project: &ProjectId) -> bool {
        quiet_at(&more(self, project), crate::agents::now_ms())
    }
}

/// Whether a report of `items` waits for the digest: once a day only
/// finished work waits; in quiet hours, all that is not an approval or a
/// failure.
pub(super) fn waits(core: &Core, project: &ProjectId, items: &[ReportItem]) -> bool {
    let more = more(core, project);
    let finished = |i: &ReportItem| matches!(i.outcome, Outcome::Done { .. });
    let can_wait =
        |i: &ReportItem| !matches!(i.outcome, Outcome::Approval | Outcome::Failed { .. });
    let waits = if quiet_at(&more, crate::agents::now_ms()) {
        items.iter().all(can_wait)
    } else {
        more.reports == Reports::Daily && items.iter().all(finished)
    };
    if waits {
        arm(core, project, &more);
    }
    waits
}

/// Whether a lead's finished step is said: "Each step", outside quiet hours.
pub(super) fn says_steps(core: &Core, project: &ProjectId) -> bool {
    let more = more(core, project);
    more.reports == Reports::Steps && !quiet_at(&more, crate::agents::now_ms())
}

/// Starts the timer of `project`'s digest unless one runs: when quiet
/// hours end, else at [`DAILY_AT`].
fn arm(core: &Core, project: &ProjectId, more: &More) {
    let Some(zone) = more.time_zone.as_deref() else {
        // Without the person's zone, a day's report comes a day later.
        return start(core, project, crate::agents::now_ms() + DAY_MS);
    };
    let at = more.quiet.as_ref().map_or(DAILY_AT, |q| q.to.as_str());
    if let Some(at_ms) = time::next_daily(at, zone, crate::agents::now_ms()) {
        start(core, project, at_ms);
    }
}

const DAY_MS: u64 = 24 * 3_600_000;

fn start(core: &Core, project: &ProjectId, at_ms: u64) {
    if !lead::arm_digest(core, project) {
        return;
    }
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let wait = at_ms.saturating_sub(crate::agents::now_ms());
    let (weak, project) = (core.downgrade(), project.clone());
    runtime.spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(wait)).await;
        let Some(core) = weak.upgrade() else { return };
        lead::disarm_digest(&core, &project);
        digest(&core, &project);
    });
}

/// Says how many tasks were reported quietly since the last digest.
fn digest(core: &Core, project: &ProjectId) {
    let entries = coordinator::entries(core, project);
    let since = entries
        .iter()
        .rposition(|e| matches!(e.said, Said::Digest { .. } | Said::Fresh))
        .map_or(0, |at| at + 1);
    let (mut settled, mut waiting) = (0u32, 0u32);
    for entry in &entries[since..] {
        if let Said::Report {
            items, quiet: true, ..
        } = &entry.said
        {
            for item in items {
                settled += 1;
                if !matches!(item.outcome, Outcome::Done { .. }) {
                    waiting += 1;
                }
            }
        }
    }
    if settled > 0 {
        coordinator::say(core, project, Said::Digest { settled, waiting });
    }
}
