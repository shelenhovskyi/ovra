//! "Leave for me" (More settings, `docs/specs/coordinator-setup.md`
//! section 6): no new part starts while the plan's five-hour window, as a
//! running Claude session tells it now, is used past what the person keeps
//! for themselves. Parts that run go on; a use Ovra cannot learn lets the
//! part start.

use super::{Result, conflict};
use crate::Core;
use crate::protocol::agents::SessionId;

/// The plan window "Leave for me" counts.
const WINDOW: &str = "5 hours";

/// Refuses a new part of the task `lead` leads while the plan leaves less
/// than the project's "Leave for me".
pub(super) async fn leaves_room(core: &Core, lead: &SessionId) -> Result<()> {
    // A caller that leads nothing is refused by the spawn itself.
    let Ok(project) = core.sessions().find(lead, |s| s.info().project) else {
        return Ok(());
    };
    let keep = core
        .project_store()
        .agent_settings()
        .ok()
        .and_then(|s| s.more.get(&project).and_then(|m| m.leave_for_me));
    let Some(keep) = keep else { return Ok(()) };
    let ctx = core.agents_ctx();
    // The lead's own plan: another account's sessions pay from another plan.
    let Ok(windows) = crate::agents::plan_usage(&ctx, Some(lead), None).await else {
        return Ok(());
    };
    let Some(used) = windows
        .iter()
        .find(|w| w.name == WINDOW)
        .map(|w| w.used_percent)
    else {
        return Ok(());
    };
    if used + u32::from(keep) <= 100 {
        return Ok(());
    }
    Err(conflict(format!(
        "the person keeps {keep}% of their plan's five-hour window for themselves and {used}% \
         of it is used: start no new part now. Finish with the parts that run, or say in your \
         answer what waits until the window starts again"
    )))
}
