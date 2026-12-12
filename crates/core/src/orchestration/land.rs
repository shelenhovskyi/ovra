//! Where a task's kept work goes (`docs/specs/pr-first.md`, ADR 0045):
//! the person's folder (Keep), or one pull request per task. The choice
//! is made at the task's first Keep, from the project's `More.lands` and
//! the forge, and stays on the task; each Keep after it lands on the same
//! branch and pull request instead of writing the folder.

use serde::{Deserialize, Serialize};

use super::{Result, conflict, publish, review};
use crate::Core;
use crate::protocol::agents::SessionMode;
use crate::protocol::orchestration::TaskId;
use crate::protocol::pr::PullRequest;
use crate::protocol::review::{ReviewId, ReviewState, ReviewWarningKind};
use crate::protocol::team::Lands;
use crate::protocol::{ErrorCode, ProtocolError};

/// Ovra's choice when the project names none. Keep until the task's PR
/// bar and the Push card below Auto are in the window (step P6).
const DEFAULT: Lands = Lands::Keep;

/// The remote a task's pull request goes to.
const REMOTE: &str = "origin";

/// Where a task's kept work goes, decided at its first Keep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "to")]
pub(super) enum Decided {
    Keep,
    PullRequest(Landing),
}

/// The task's branch and the review item that holds its pull request.
/// The pull request itself, and the head Ovra last pushed, stay on that
/// item only (`pr.update` and the agent's approved push move them there).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Landing {
    remote: String,
    base: String,
    branch: String,
    /// The item whose work landed last, once any did.
    #[serde(default)]
    holder: Option<ReviewId>,
    /// Ovra marked its pull request ready for review.
    #[serde(default)]
    ready: bool,
}

/// The landing a Keep of `entry` goes to, or `None` for the folder.
/// Decides for the task at its first Keep.
pub(super) async fn wanted(core: &Core, entry: &review::Entry) -> Result<Option<Landing>> {
    if entry.mode == SessionMode::Direct {
        return Ok(None);
    }
    let Some(task) = super::tasks::of_worker(core, &entry.session) else {
        return Ok(None);
    };
    // A linked repository's work never goes on the task's pull request
    // (multi-repository landing is step P8).
    if entry.project != task.project {
        return Ok(None);
    }
    if let Some(decided) = task.lands {
        return Ok(match decided {
            Decided::Keep => None,
            Decided::PullRequest(landing) => Some(landing),
        });
    }
    let decided = decide(core, entry, &task).await?;
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let Some(task) = guard.tasks.iter_mut().find(|t| t.id == task.id) else {
        return Ok(None);
    };
    // A Keep of another part may have decided meanwhile: the first wins.
    let decided = task.lands.get_or_insert(decided).clone();
    state.save(&guard);
    Ok(match decided {
        Decided::Keep => None,
        Decided::PullRequest(landing) => Some(landing),
    })
}

/// Whether a Keep of `entry` may land on a pull request: its task
/// decided so, or has not decided and its project does not keep. Its copy
/// then never takes in the person's folder (`behind`), which would reach
/// the remote unseen.
pub(super) fn may_land(core: &Core, entry: &review::Entry) -> bool {
    if entry.mode == SessionMode::Direct {
        return false;
    }
    let Some(task) = super::tasks::of_worker(core, &entry.session) else {
        return false;
    };
    if entry.project != task.project {
        return false;
    }
    match task.lands {
        Some(Decided::PullRequest(_)) => true,
        Some(Decided::Keep) => false,
        None => setting(core, entry).is_ok_and(|l| l != Lands::Keep),
    }
}

/// What the project of `entry` says, else Ovra's default.
fn setting(core: &Core, entry: &review::Entry) -> Result<Lands> {
    let settings = core.project_store().agent_settings()?;
    let more = settings.more.get(&entry.project);
    Ok(more.and_then(|m| m.lands).unwrap_or(DEFAULT))
}

async fn decide(core: &Core, entry: &review::Entry, task: &super::tasks::Entry) -> Result<Decided> {
    let lands = setting(core, entry)?;
    if lands == Lands::Keep {
        return Ok(Decided::Keep);
    }
    // Multi-repository tasks land in the folder until step P8; a task
    // with work in the folder already does not move to a pull request.
    let multi = task.workers.iter().any(|w| !w.repos.is_empty());
    // A task that others start after builds on the folder: they start
    // from the project once it is kept there (`docs/specs/task-after-task.md`).
    let (kept, followed) = {
        let state = core.orchestration_state();
        let guard = state.lock();
        let kept = guard.reviews.iter().any(|r| {
            task.has_session(&r.session)
                && matches!(r.state, ReviewState::Approved | ReviewState::PartlyApproved)
        });
        let followed = guard
            .tasks
            .iter()
            .any(|t| t.after.as_ref().is_some_and(|a| a.task == task.id));
        (kept, followed)
    };
    if multi || kept || followed {
        return Ok(Decided::Keep);
    }
    // A pull request the person opened for this item already is the
    // task's: its work goes on there.
    if let Some(pr) = entry.pull_request.as_ref().filter(|p| p.remote == REMOTE) {
        return Ok(Decided::PullRequest(Landing {
            remote: pr.remote.clone(),
            base: pr.base.clone(),
            branch: pr.branch.clone(),
            holder: Some(entry.id.clone()),
            ready: false,
        }));
    }
    match landing(core, entry).await? {
        Ok(landing) => Ok(Decided::PullRequest(landing)),
        Err(reason) if lands == Lands::Auto => {
            super::board::record(core, &task.id, format!("Kept here: {reason}"));
            Ok(Decided::Keep)
        }
        // Not kept on the task: a sign-in later lets the next Keep land.
        Err(reason) => Err(ProtocolError::new(ErrorCode::Unavailable, reason)),
    }
}

/// The task's branch on `origin`, or why the forge cannot take a pull
/// request for it now: its CLI not installed or not signed in, or a
/// repository the forge does not call private. A failing call is an
/// error, never a reason: it decides nothing for the task.
async fn landing(
    core: &Core,
    entry: &review::Entry,
) -> Result<std::result::Result<Landing, String>> {
    let (_, worker, root) = publish::worker_item(core, &entry.id)?;
    let forge = core.forge();
    let status = forge.status(root.clone(), REMOTE.to_owned()).await?;
    if !(status.installed && status.signed_in) {
        return Ok(Err(
            "a pull request needs GitHub CLI (gh) or GitLab CLI (glab) signed in for the \
             project's origin"
                .to_owned(),
        ));
    }
    let Some(repo) = status.repo else {
        return Ok(Err(
            "Ovra could not tell which repository the project's origin is".to_owned(),
        ));
    };
    // A pull request opens at the first kept change only where the
    // forge says the repository is private; a public one waits for the
    // task to be ready (step P4), so its work is kept here until then.
    if !forge.repo(root.clone(), repo).await?.private {
        return Ok(Err(
            "the repository is not private, and Ovra opens pull requests at the first \
             kept change only in private ones; set \"Tasks end as\" to Keep here"
                .to_owned(),
        ));
    }
    Ok(Ok(Landing {
        remote: REMOTE.to_owned(),
        base: publish::default_base(core, root, REMOTE).await,
        branch: crate::pr::ref_name(&worker.branch)?,
        holder: None,
        ready: false,
    }))
}

/// Lands item `entry`'s work on the task's pull request instead of the
/// folder: the first opens it as a draft, each later one is one more
/// commit on its branch. Returns the pull request.
pub(super) async fn take(
    core: &Core,
    entry: &review::Entry,
    landing: Landing,
    fingerprint: Option<String>,
    include_protected: bool,
) -> Result<PullRequest> {
    let id = &entry.id;
    let snapshot = publish::landed_snapshot(core, entry, fingerprint, include_protected).await?;
    // A line that looks like a key never reaches the remote unless the
    // person called it fine, whoever's Keep this is (spec: before every
    // push, Ovra's leak check runs on the diff).
    let warnings = super::warnings::of(core, entry).await?;
    if let Some(key) = warnings.iter().find(|w| w.kind == ReviewWarningKind::Key) {
        let at = key.line.map_or_else(String::new, |l| format!(":{l}"));
        return Err(conflict(format!(
            "{}{at} looks like {}; Ovra pushes it only once the person calls it fine in Review",
            key.path,
            key.text.as_deref().unwrap_or("a key"),
        )));
    }
    let held = landing
        .holder
        .as_ref()
        .and_then(|h| review::find(core, h).ok())
        .and_then(|h| h.pull_request);
    let pr = match held {
        None => {
            let to = (
                landing.remote.as_str(),
                landing.base.as_str(),
                landing.branch.as_str(),
            );
            publish::land_first(core, id, to, snapshot).await?
        }
        Some(pr) if pr.branch != landing.branch || pr.remote != landing.remote => {
            return Err(conflict("the task's pull request moved to another branch"));
        }
        Some(pr) => {
            // An item that landed before goes on from what it landed
            // then; another part from where its copy started.
            let own = entry
                .pull_request
                .as_ref()
                .is_some_and(|p| p.branch == pr.branch && p.remote == pr.remote);
            let start = entry
                .published_from
                .clone()
                .filter(|_| own)
                .unwrap_or_else(|| entry.workspace.base.clone());
            publish::land_more(core, id, pr, start, snapshot).await?
        }
    };
    let state = core.orchestration_state();
    let mut guard = state.lock();
    if let Some(Decided::PullRequest(landing)) = guard
        .tasks
        .iter_mut()
        .find(|t| t.has_session(&entry.session))
        .and_then(|t| t.lands.as_mut())
    {
        landing.holder = Some(id.clone());
    }
    state.save(&guard);
    Ok(pr)
}

/// Task `task` settled with its work on its pull request: Ovra marks the
/// draft ready for review, once (spec: "Ready for review"), which starts
/// server CI in the recommended CI mode. The outcome is a board line.
pub(super) async fn ready(core: &Core, task: &TaskId) {
    let landing = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| &t.id == task)
        .and_then(|t| t.lands.clone());
    let Some(Decided::PullRequest(landing)) = landing else {
        return;
    };
    if landing.ready {
        return;
    }
    let Some(holder) = landing.holder.and_then(|h| review::find(core, &h).ok()) else {
        return;
    };
    let Some(pr) = holder.pull_request.clone() else {
        return;
    };
    let said = match readied(core, &holder, &pr).await {
        Ok(()) => {
            let state = core.orchestration_state();
            let mut guard = state.lock();
            if let Some(Decided::PullRequest(l)) = guard
                .tasks
                .iter_mut()
                .find(|t| &t.id == task)
                .and_then(|t| t.lands.as_mut())
            {
                l.ready = true;
            }
            state.save(&guard);
            format!("Pull request #{} is ready for review.", pr.number)
        }
        Err(e) => format!(
            "Could not mark pull request #{} ready for review: {}",
            pr.number, e.message
        ),
    };
    super::board::record(core, task, said);
}

async fn readied(core: &Core, holder: &review::Entry, pr: &PullRequest) -> Result<()> {
    let root = core.root(&holder.project)?;
    let Some(repo) = pr.repo.clone() else {
        return Err(conflict("the pull request names no repository"));
    };
    core.forge().ready(root, repo, pr.number).await
}

/// Item `id` landed on its task's pull request: the line the task's
/// coordinator reads.
pub(super) fn said(pr: &PullRequest) -> String {
    format!(
        "Landed on the task's pull request #{} ({}), not in the person's folder.",
        pr.number, pr.url
    )
}

#[cfg(test)]
mod tests;
