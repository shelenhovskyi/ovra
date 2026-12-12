//! Where a task's kept work goes (`docs/specs/pr-first.md`, ADR 0045):
//! the person's folder (Keep), or one pull request per task. The choice
//! is made at the task's first Keep, from the project's `More.lands` and
//! the forge, and stays on the task; each Keep after it lands on the same
//! branch and pull request instead of writing the folder.

pub(super) mod comments;
pub(super) mod fixes;
pub(super) mod offline;
pub(super) mod replies;

use serde::{Deserialize, Serialize};

use super::{Result, conflict, publish, review};
use crate::Core;
use crate::protocol::agents::SessionMode;
use crate::protocol::board::EntryId;
use crate::protocol::orchestration::TaskId;
use crate::protocol::pr::PullRequest;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::{ReviewId, ReviewState, ReviewWarningKind};
use crate::protocol::team::Lands;
use crate::protocol::{ErrorCode, ProtocolError};

/// Ovra's choice when the project names none: a pull request where the
/// forge can open one (step P6), else Keep.
const DEFAULT: Lands = Lands::Auto;

/// Why a project whose `origin` is on no host keeps its work: said only
/// when the person chose pull requests, never under Ovra's default.
const NO_FORGE: &str = "the project has no origin remote on GitHub or GitLab";

/// The remote a task's pull request goes to.
const REMOTE: &str = "origin";

/// Heads of a task's branch remembered (`Landing::heads`).
const HEADS: usize = 32;

/// Where a task's kept work goes, decided at its first Keep.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "to")]
pub(super) enum Decided {
    Keep,
    PullRequest(Box<Landing>),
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
    pub(super) ready: bool,
    /// The task settled done on it and has not worked since: only then
    /// may the merge agreement merge it.
    #[serde(default)]
    pub(super) settled: bool,
    /// It merged (`merge_pr`).
    #[serde(default)]
    pub(super) merged: bool,
    /// The server was asked to merge it once its checks and rules pass,
    /// and has not yet: nothing more lands on it meanwhile.
    #[serde(default)]
    pub(super) queued: Option<Queued>,
    /// A merge of it is being asked now (not saved).
    #[serde(skip)]
    pub(super) merging: bool,
    /// A push onto its branch is going out now (not saved): no merge
    /// meanwhile ([`begin_push`]).
    #[serde(skip)]
    pub(super) pushing: bool,
    /// Since it last turned ready or took a push, a status showed a check
    /// still running on the head Ovra pushed: the checks that pass now
    /// are that run, not ones from before (a draft-time lint).
    #[serde(default)]
    pub(super) ran: bool,
    /// The heads Ovra pushed to the branch, oldest first (at most
    /// [`HEADS`]): a status that names an earlier one is a read from
    /// before the last push, or the server not caught up yet.
    #[serde(default)]
    pub(super) heads: Vec<String>,
    /// The head and the line the board said last about why it waits for
    /// the person's Merge, so each is said once.
    #[serde(default)]
    pub(super) waits_said: Option<String>,
    /// The merge question Ovra put on this task's board for its project
    /// (`merge_pr::ask`), once it did.
    #[serde(default)]
    pub(super) asked: Option<EntryId>,
    /// The Keeps whose pushes wait for the network, one per item
    /// ([`offline`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) offline: Vec<offline::Waiting>,
    /// The head whose failed check went to the agent, or was said on the
    /// board, last ([`fixes`]).
    #[serde(default)]
    pub(super) failed_on: Option<String>,
    /// Failed checks sent to the agent since a head last passed, one more
    /// once the board said they still fail.
    #[serde(default)]
    pub(super) fixes: u8,
    /// The pull request's comments handled already, by id, the newest
    /// ([`comments`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) comments_seen: Vec<String>,
    /// The comments that reached the task's agent, by id, while the
    /// server lists them: the only ones it may reply to ([`replies`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) comments_handed: Vec<String>,
    /// Comments from people without write access, waiting for the person.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) held_comments: Vec<crate::protocol::pr::PrComment>,
    /// Agents' replies waiting for the person's Post ([`replies`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) reply_drafts: Vec<replies::Draft>,
    /// When its comments were last read (not saved).
    #[serde(skip)]
    pub(super) comments_read: Option<tokio::time::Instant>,
}

/// A merge the server finishes once checks and rules pass.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Queued {
    /// The head it was asked at.
    pub(super) head: String,
    /// The project's merge agreement asked, not the person's press.
    pub(super) agreed: bool,
}

/// The task's landing and the item that holds its pull request, once one
/// landed.
pub(super) fn of_task(core: &Core, task: &TaskId) -> Option<(Landing, review::Entry)> {
    let lands = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| &t.id == task)
        .and_then(|t| t.lands.clone());
    let Some(Decided::PullRequest(landing)) = lands else {
        return None;
    };
    let holder = review::find(core, landing.holder.as_ref()?).ok()?;
    Some((*landing, holder))
}

/// Task `task`'s landing in `state`, for a change made under a lock the
/// caller holds (and saves); `None` when the task has none.
pub(super) fn landing_in<'a>(
    state: &'a mut super::State,
    task: &TaskId,
) -> Option<&'a mut Landing> {
    match state
        .tasks
        .iter_mut()
        .find(|t| &t.id == task)
        .and_then(|t| t.lands.as_mut())
    {
        Some(Decided::PullRequest(landing)) => Some(landing),
        _ => None,
    }
}

/// Changes task `task`'s landing under the state lock, saved; `None`
/// when the task has none.
pub(super) fn with<R>(core: &Core, task: &TaskId, f: impl FnOnce(&mut Landing) -> R) -> Option<R> {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let Some(Decided::PullRequest(landing)) = guard
        .tasks
        .iter_mut()
        .find(|t| &t.id == task)
        .and_then(|t| t.lands.as_mut())
    else {
        return None;
    };
    let before = landing.clone();
    let out = f(landing);
    let changed = (*landing != before)
        .then(|| landing.holder.clone())
        .flatten();
    if *landing != before {
        state.save(&guard);
    }
    drop(guard);
    // What the task's bar shows (`pr.task`) may have changed with it.
    if let Some(entry) = changed.and_then(|id| review::find(core, &id).ok()) {
        publish::emit(core, &entry);
    }
    Some(out)
}

/// Refuses more work on `remote`/`branch` when it is the pull request
/// branch of the task of `session` and that pull request merged or is
/// set to merge: a commit added now would merge unseen, or not at all.
pub(super) fn open_for_more(
    core: &Core,
    session: &crate::protocol::agents::SessionId,
    remote: &str,
    branch: &str,
) -> Result<()> {
    let state = core.orchestration_state().lock();
    let landing = state
        .tasks
        .iter()
        .find(|t| t.has_session(session))
        .and_then(|t| match &t.lands {
            Some(Decided::PullRequest(l)) if l.remote == remote && l.branch == branch => Some(l),
            _ => None,
        });
    landing.map_or(Ok(()), |l| still_open(l))
}

/// Refuses work onto a landing that merged, is set to merge or merging.
fn still_open(l: &Landing) -> Result<()> {
    if l.merged {
        Err(conflict(
            "the task's pull request merged; Ovra adds nothing more to it",
        ))
    } else if l.queued.is_some() || l.merging {
        Err(conflict(
            "the task's pull request is set to merge; Ovra adds nothing to it until it merges",
        ))
    } else {
        Ok(())
    }
}

/// A push onto a task's pull request branch, claimed from just before it
/// goes out until the head it leaves is saved; released when dropped.
pub(super) struct PushClaim {
    core: Core,
    task: TaskId,
    holder: Option<ReviewId>,
    /// The head Ovra last pushed to the branch: the push must build on it.
    pub(super) expect: Option<String>,
}

impl PushClaim {
    pub(super) fn task(&self) -> &TaskId {
        &self.task
    }

    /// The push left the branch at `commit`: the pull request's one home
    /// (the holder item) says so, whichever item of the task pushed.
    pub(super) fn landed(&self, commit: &str) -> Result<()> {
        pushed_head(&self.core, &self.task, commit);
        let Some(holder) = &self.holder else {
            return Ok(());
        };
        review::update(&self.core, holder, |e| {
            if let Some(pr) = e.pull_request.as_mut() {
                pr.pushed = commit.to_owned();
            }
        })?;
        Ok(())
    }
}

/// Ovra pushed `commit` to task `task`'s branch.
fn pushed_head(core: &Core, task: &TaskId, commit: &str) {
    with(core, task, |l| {
        if !l.heads.iter().any(|h| h == commit) {
            l.heads.push(commit.to_owned());
        }
        let over = l.heads.len().saturating_sub(HEADS);
        l.heads.drain(..over);
    });
}

impl Landing {
    /// Whether `head` is one Ovra pushed before `now`.
    pub(super) fn earlier(&self, head: &str, now: &str) -> bool {
        head != now && self.heads.iter().any(|h| h == head)
    }
}

/// A merge of a task's pull request under way; released when dropped,
/// however the merge ends.
pub(super) struct MergeClaim {
    core: Core,
    task: TaskId,
}

impl Drop for MergeClaim {
    fn drop(&mut self) {
        with(&self.core, &self.task, |l| l.merging = false);
    }
}

/// Claims the merge of task `task`'s pull request when `free` lets it
/// (under the state lock), and no push or other merge holds it.
pub(super) fn claim_merge(
    core: &Core,
    task: &TaskId,
    free: impl FnOnce(&Landing) -> Result<()>,
) -> Result<MergeClaim> {
    let claimed = with(core, task, |l| {
        free(l)?;
        if l.merging {
            return Err(conflict("the task's pull request is merging now"));
        }
        if l.pushing {
            return Err(conflict(
                "a push to the task's pull request is going out; look at it again",
            ));
        }
        l.merging = true;
        Ok(())
    });
    claimed.unwrap_or_else(|| Err(conflict("this task has no pull request")))?;
    Ok(MergeClaim {
        core: core.clone(),
        task: task.clone(),
    })
}

impl Drop for PushClaim {
    fn drop(&mut self) {
        with(&self.core, &self.task, |l| l.pushing = false);
    }
}

/// Claims a push to `remote`/`branch` when it is the pull request branch
/// of the task of `session`: refused while that pull request merged, is
/// set to merge, merging or taking another push, and no merge starts
/// until the claim is dropped. `None`: not a task's pull request branch.
pub(super) fn begin_push(
    core: &Core,
    session: &crate::protocol::agents::SessionId,
    remote: &str,
    branch: &str,
) -> Result<Option<PushClaim>> {
    let state = core.orchestration_state();
    let mut guard = state.lock();
    let guard = &mut *guard;
    let Some(task) = guard.tasks.iter_mut().find(|t| t.has_session(session)) else {
        return Ok(None);
    };
    let Some(Decided::PullRequest(landing)) = task.lands.as_mut() else {
        return Ok(None);
    };
    if landing.remote != remote || landing.branch != branch {
        return Ok(None);
    }
    still_open(landing)?;
    if landing.pushing {
        return Err(conflict(
            "another push to the task's pull request is going out; try again",
        ));
    }
    landing.pushing = true;
    landing.ran = false;
    let holder = landing.holder.clone();
    let expect = landing.holder.as_ref().and_then(|h| {
        let holder = guard.reviews.iter().find(|r| &r.id == h)?;
        let pr = holder.pull_request.as_ref()?;
        (pr.remote == remote && pr.branch == branch).then(|| pr.pushed.clone())
    });
    Ok(Some(PushClaim {
        core: core.clone(),
        task: task.id.clone(),
        holder,
        expect,
    }))
}

/// Whether `entry` holds its task's pull request and it waits to merge:
/// ready, or set to merge on the server, and not merged yet. It is
/// followed until then, so a merge made on the server is seen.
pub(super) fn waits_to_merge(state: &super::State, entry: &review::Entry) -> bool {
    state
        .tasks
        .iter()
        .find(|t| t.has_session(&entry.session))
        .is_some_and(|t| match &t.lands {
            Some(Decided::PullRequest(l)) => {
                l.holder.as_ref() == Some(&entry.id) && !l.merged && (l.ready || l.queued.is_some())
            }
            _ => false,
        })
}

/// Project `project`'s tasks, each with the merge question it asked and
/// the item holding its pull request that waits to merge, if one does.
pub(super) fn of_project(
    core: &Core,
    project: &ProjectId,
) -> Vec<(TaskId, Option<EntryId>, Option<ReviewId>)> {
    let state = core.orchestration_state().lock();
    state
        .tasks
        .iter()
        .filter(|t| &t.project == project)
        .filter_map(|t| match &t.lands {
            Some(Decided::PullRequest(l)) => {
                let waits = l
                    .holder
                    .as_ref()
                    .filter(|_| !l.merged && (l.ready || l.queued.is_some()));
                Some((t.id.clone(), l.asked.clone(), waits.cloned()))
            }
            _ => None,
        })
        .collect()
}

/// Task `task` works again: its pull request no longer merges by the
/// agreement until it settles done again.
pub(super) fn works_again(core: &Core, task: &TaskId) {
    with(core, task, |l| {
        l.settled = false;
        l.ran = false;
    });
}

impl Landing {
    fn new(remote: String, base: String, branch: String) -> Self {
        Self {
            remote,
            base,
            branch,
            holder: None,
            ready: false,
            settled: false,
            merged: false,
            queued: None,
            merging: false,
            pushing: false,
            ran: false,
            heads: Vec::new(),
            waits_said: None,
            asked: None,
            offline: Vec::new(),
            failed_on: None,
            fixes: 0,
            comments_seen: Vec::new(),
            held_comments: Vec::new(),
            comments_handed: Vec::new(),
            reply_drafts: Vec::new(),
            comments_read: None,
        }
    }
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
        return match decided {
            Decided::Keep => Ok(None),
            // Work after the merge would need a second pull request,
            // which a task does not open yet.
            Decided::PullRequest(landing) if landing.merged => Err(conflict(
                "the task's pull request merged; start a new task for more work",
            )),
            Decided::PullRequest(landing) => Ok(Some(*landing)),
        };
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
        Decided::PullRequest(landing) => Some(*landing),
    })
}

/// Whether Ovra's own Keep of `entry` (auto-keep, the lead settling
/// alone, a Keep that waited for the network) may push to `landing`, as
/// an agent's push to the task's branch would go out without asking
/// (`push.rs`, `docs/specs/pr-first.md`): a project rule for the branch
/// decides first (Auto lets it; Deny or Ask holds it, for the person's
/// Keep); without one, it goes on the person's own machine from Auto up,
/// or once the task's pull request is open. An
/// unreadable policy lets nothing.
pub(super) fn ovra_may_push(core: &Core, entry: &review::Entry, landing: &Landing) -> bool {
    let Ok(policy) = core.project_store().policy(&entry.project) else {
        return false;
    };
    let target = crate::policy::PushTarget {
        remote: &landing.remote,
        branch: &landing.branch,
        protected: false,
    };
    match crate::policy::decide_push(&policy, &target) {
        Some((action, _)) => action == crate::protocol::policy::PolicyAction::Auto,
        None if core.on_remote_machine() => false,
        None => {
            let as_person = crate::agents::decides_at(core, &entry.session)
                >= Some(crate::protocol::policy::AccessLevel::Auto);
            as_person
                || landing
                    .holder
                    .as_ref()
                    .and_then(|h| review::find(core, h).ok())
                    .is_some_and(|h| h.pull_request.is_some())
        }
    }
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
        return Ok(Decided::PullRequest(Box::new(Landing {
            holder: Some(entry.id.clone()),
            ..Landing::new(pr.remote.clone(), pr.base.clone(), pr.branch.clone())
        })));
    }
    // Under Auto, a build without the forge service keeps the work here,
    // as a forge that says no does; any other failing call decides nothing.
    let found = match landing(core, entry).await {
        Ok(found) => found,
        Err(e) if lands == Lands::Auto && e.code == ErrorCode::Unavailable => {
            Err(format!("pull requests need the forge: {}", e.message))
        }
        Err(e) => return Err(e),
    };
    match found {
        Ok(landing) => Ok(Decided::PullRequest(Box::new(landing))),
        Err(reason) if lands == Lands::Auto => {
            if reason != NO_FORGE {
                super::board::record(core, &task.id, format!("Kept here: {reason}"));
            }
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
    // No origin on a host at all: nothing to open a pull request on, and
    // nothing for the person to do about it (`NO_FORGE`).
    if status.host.is_none() {
        return Ok(Err(NO_FORGE.to_owned()));
    }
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
    let base = publish::default_base(core, root, REMOTE).await;
    let branch = crate::pr::ref_name(&worker.branch)?;
    Ok(Ok(Landing::new(REMOTE.to_owned(), base, branch)))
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
    open_for_more(core, &entry.session, &landing.remote, &landing.branch)?;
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
    let task = guard
        .tasks
        .iter_mut()
        .find(|t| t.has_session(&entry.session));
    let task_id = task.as_ref().map(|t| t.id.clone());
    if let Some(Decided::PullRequest(landing)) = task.and_then(|t| t.lands.as_mut()) {
        landing.holder = Some(id.clone());
    }
    state.save(&guard);
    drop(guard);
    if let Some(task) = task_id {
        pushed_head(core, &task, &pr.pushed);
    }
    Ok(pr)
}

/// Task `task` settled with its work on its pull request: Ovra marks the
/// draft ready for review, once (spec: "Ready for review"), which starts
/// server CI in the recommended CI mode. The outcome is a board line.
/// Its checks are then followed; the merge agreement decides only on a
/// later look, never on the status read before the new checks register.
pub(super) async fn ready(core: &Core, task: &TaskId) {
    let Some((landing, holder)) = of_task(core, task) else {
        return;
    };
    let Some(pr) = holder.pull_request.clone() else {
        return;
    };
    if landing.ready {
        with(core, task, |l| l.settled = true);
        publish::follow(core, &holder.id);
        return;
    }
    let said = match readied(core, &holder, &pr).await {
        Ok(()) => {
            with(core, task, |l| {
                l.ready = true;
                l.settled = true;
                l.ran = false;
            });
            publish::follow(core, &holder.id);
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

/// Task `task`'s pull request as its bar shows it (`pr.task`).
pub(super) fn shown(core: &Core, task: &TaskId) -> Option<crate::protocol::pr::TaskPullRequest> {
    let (landing, holder) = of_task(core, task)?;
    let pull_request = holder.pull_request?;
    Some(crate::protocol::pr::TaskPullRequest {
        pull_request,
        ready: landing.ready,
        merged: landing.merged,
        queued: landing.queued.map(|q| q.head),
        held_comments: landing.held_comments,
        reply_drafts: landing
            .reply_drafts
            .into_iter()
            .map(|d| crate::protocol::pr::PrReplyDraft {
                comment: d.comment,
                body: d.body,
            })
            .collect(),
    })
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
