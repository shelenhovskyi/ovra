//! Review items: one per session with a workspace. `open` until a person
//! approves or rejects it; a comment reopens it and continues the session.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::{Result, Workspace, conflict, not_found};
use crate::Core;
use crate::agents;
use crate::path::RelPath;
use crate::protected;
use crate::protocol::agents::{MessageFrom, SessionId, SessionMode};
use crate::protocol::audit::{AuditEvent, MAX_AUDIT_FILES, ReviewAction};
use crate::protocol::fs::{FileBody, FileContent};
use crate::protocol::orchestration::KeptWhy;
use crate::protocol::policy::AccessLevel;
use crate::protocol::pr::PullRequest;
use crate::protocol::projects::ProjectId;
use crate::protocol::review::{
    ChangeKind, ChangedBy, FileChange, GitFileChange, Held, LineComment, ReviewCheckState,
    ReviewEvent, ReviewId, ReviewItem, ReviewRequest, ReviewResponse, ReviewState,
};
use crate::protocol::{ErrorCode, OkResponse, ProtocolError, Response};
use crate::services::{Delta, GitFiles, Worktrees};

/// Room left in a message for the words around a rejected diff.
const WRAPPER_BYTES: usize = 256;

/// A decided item keeps the diffs of at most this many files, and of at
/// most this many bytes in all; a bigger change keeps only its file list.
const KEPT_DIFF_FILES: usize = 50;
const KEPT_DIFF_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Entry {
    pub(super) id: ReviewId,
    pub(super) project: ProjectId,
    pub(super) session: SessionId,
    pub(super) mode: SessionMode,
    pub(super) workspace: Workspace,
    pub(super) state: ReviewState,
    pub(super) summary: Option<String>,
    /// The agent asked for a review, so the item shows even without changes.
    pub(super) requested: bool,
    /// The copy's tree the request described (ADR 0042 decision 8): a
    /// later turn that changes it and asks for nothing voids the request
    /// (`super::parts`); `None` until read, and for older items.
    #[serde(default)]
    pub(super) requested_tree: Option<String>,
    /// How many requests for review this item got: names the request a
    /// part's turn end read (`super::parts`).
    #[serde(default)]
    pub(super) requests: u64,
    /// The diff of the last reject, sent with the next comment.
    rejected: Option<String>,
    /// The files as they were when the person decided, kept as the record
    /// of what was approved or rejected.
    #[serde(default)]
    decided: Vec<FileChange>,
    /// The diffs of `decided`'s files, by path, if they were small enough.
    #[serde(default)]
    decided_diffs: BTreeMap<String, String>,
    /// A worker's files approve did not copy.
    #[serde(default)]
    not_copied: Vec<String>,
    /// The last `review.take`, while it can be undone.
    #[serde(default)]
    taken: Option<Taken>,
    /// Hooks and config as they had changed when the person decided, kept
    /// with `decided`.
    #[serde(default)]
    decided_git: Option<GitSeen>,
    /// The pull request it was published as (`publish`).
    #[serde(default)]
    pub(super) pull_request: Option<PullRequest>,
    /// The snapshot of the worker's worktree last pushed to it, which the
    /// next update picks from.
    #[serde(default)]
    pub(super) published_from: Option<String>,
    /// A push `pr.create` made whose pull request was not opened yet: a
    /// retry goes on from it instead of being refused by the lease.
    #[serde(default)]
    pub(super) pending_push: Option<super::publish::PendingPush>,
    /// The worker's last own push (`push`): the next one, and an Update of
    /// its pull request, pick from its snapshot onto it.
    #[serde(default)]
    pub(super) agent_pushed: Option<super::push::AgentPush>,
    /// A `merge` whose conflicts the worker is resolving.
    #[serde(default)]
    pub(super) merging: Option<super::merge::Merging>,
    /// What the agent's `request_review` asked Keep to do with git.
    #[serde(default)]
    pub(super) wants: Option<Wants>,
    /// The last `review.discard_hunk`, while it can be undone.
    #[serde(default)]
    pub(super) discarded: Option<super::hunks::Discarded>,
    /// Files the person discarded parts of since the agent last heard
    /// from them: the next comment tells it.
    #[serde(default)]
    pub(super) discards: BTreeSet<String>,
    /// The project's last finished check of this item.
    #[serde(default)]
    pub(super) check: Option<super::check::Saved>,
    /// What `review.update` brought in since the agent last heard from the
    /// person: the next comment tells it.
    #[serde(default)]
    pub(super) updates: super::behind::Updates,
    /// The last keep, while it can be undone (`review.undo_keep`).
    #[serde(default)]
    kept: Option<Kept>,
    /// A kept worker's base from before the keep: a pull request of the
    /// kept changes compares from it (`kept_view`).
    #[serde(default)]
    kept_from: Option<String>,
    /// A worker's worktree as its latest turn started, when an earlier turn
    /// came before it: the last step compares from it (`super::step`).
    #[serde(default)]
    pub(super) step: Option<String>,
    /// A worker's copy as each turn started, to go back to
    /// (`super::copy_turns`).
    #[serde(default)]
    pub(super) turns: super::copy_turns::Turns,
    /// `ReviewItem::ready_ms`.
    #[serde(default)]
    ready_ms: Option<u64>,
    /// When it became ready, in [`super::settle::tick`]s of this run of
    /// Ovra: the person's words that settle it come after (`settle`).
    #[serde(skip)]
    pub(super) ready_tick: u64,
    /// `ReviewItem::auto_kept`.
    #[serde(default)]
    pub(super) auto_kept: bool,
    /// `ReviewItem::in_project`.
    #[serde(default)]
    pub(super) in_project: bool,
    /// The person took the item in hand (asked for changes, discarded a
    /// part, brought the project in, undid a decision): it waits for their
    /// own Keep (`docs/specs/auto-keep.md`).
    #[serde(default)]
    pub(super) manual: bool,
    /// Ovra asked its agent once to check work it said it had not
    /// checked, before keeping it (`auto_keep`).
    #[serde(default)]
    pub(super) asked_to_check: bool,
    /// `ReviewItem::held`: what Ovra's last look found (`auto_keep`).
    #[serde(default)]
    pub(super) held: Option<Held>,
    /// Files its agent was told to combine with the project's version
    /// (`behind::combine`): no Keep while one still holds a conflict
    /// marker.
    #[serde(default)]
    pub(super) combining: Vec<String>,
    /// A worker's discarded work, for `review.undo_reject` within
    /// [`UNDO_DISCARD_MS`]: its copy is kept that long.
    #[serde(default)]
    unreject: Option<Unreject>,
    /// The `Key` warnings the person called fine (`review.key_fine`), by
    /// `leaks::fine_key`; the next item of the same session keeps them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) keys_fine: Vec<String>,
    /// What the task's lead hears about keys in the agent's lines when it
    /// asks for review (`leaks::lead_note`), from `request_review` until
    /// the turn ends.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(super) keys_said: String,
}

/// How long a worker's discarded work can be brought back (owner,
/// 2026-12-05: Discard acts at once, with Undo for a day); after it, the
/// copy goes at the next clean-up.
pub(super) const UNDO_DISCARD_MS: u64 = 24 * 60 * 60 * 1000;

/// A worker's worktree as it was just before Discard put it back.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Unreject {
    /// The snapshot of the worktree before the restore.
    tree: String,
    /// When it was discarded, in ms since the Unix epoch.
    at_ms: u64,
}

impl Unreject {
    fn fresh(&self) -> bool {
        agents::now_ms().saturating_sub(self.at_ms) < UNDO_DISCARD_MS
    }
}

/// Lets every discard's day pass, in tests.
#[cfg(test)]
pub(super) fn age_discards(core: &Core) {
    let state = core.orchestration_state();
    let mut state = state.lock();
    for entry in &mut state.reviews {
        if let Some(u) = entry.unreject.as_mut() {
            u.at_ms = 0;
        }
    }
}

/// Ends the Undo of every discard in `project`: the person is removing it.
pub(super) fn end_discard_undo(core: &Core, project: &ProjectId) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let mut ended = false;
    for entry in state.reviews.iter_mut().filter(|r| &r.project == project) {
        ended |= entry.unreject.take().is_some();
    }
    if ended {
        orchestration.save(&state);
    }
}

/// A worker's discard that can still be undone.
fn undoable_reject(entry: &Entry) -> bool {
    entry.mode != SessionMode::Direct
        && entry.state == ReviewState::Rejected
        && entry.unreject.as_ref().is_some_and(Unreject::fresh)
}

/// `entry` keeps its worker's folder for the person: partly approved, a
/// replace that can be undone, or a push whose pull request did not open.
fn held_for_person(entry: &Entry) -> bool {
    held_why(entry).is_some()
}

/// Why [`held_for_person`].
fn held_why(entry: &Entry) -> Option<KeptWhy> {
    if entry.state == ReviewState::PartlyApproved {
        Some(KeptWhy::PartlyKept)
    } else if entry.taken.is_some() {
        Some(KeptWhy::CanUndo)
    } else if entry
        .pending_push
        .as_ref()
        .is_some_and(|p| p.waits_for_pr())
        && entry.pull_request.is_none()
    {
        Some(KeptWhy::PullRequest)
    } else {
        None
    }
}

/// `session`'s latest item in `project` if nobody decided on it yet and no
/// item of the session keeps its folder for the person.
pub(super) fn undecided(core: &Core, session: &SessionId, project: &ProjectId) -> Option<Entry> {
    let state = core.orchestration_state();
    let state = state.lock();
    let mut mine = state
        .reviews
        .iter()
        .filter(|r| &r.session == session && &r.project == project);
    let latest = mine.clone().next_back()?;
    let open = latest.state == ReviewState::Open && latest.pending_push.is_none();
    (open && !mine.any(held_for_person)).then(|| latest.clone())
}

/// Open, or published and so still the worker's live work.
pub(super) fn live(state: ReviewState) -> bool {
    matches!(state, ReviewState::Open | ReviewState::Published)
}

impl Entry {
    /// Some of its files were taken into the person's folder.
    pub(super) fn has_take(&self) -> bool {
        self.taken.is_some()
    }
}

/// A decided item's files and the diffs kept of them.
pub(super) fn decided(entry: &Entry) -> (&[FileChange], &BTreeMap<String, String>) {
    (&entry.decided, &entry.decided_diffs)
}

/// What changed in the repository's hooks and config since a session
/// started ([`git_seen`]).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct GitSeen {
    changes: Vec<GitFileChange>,
    /// They could not be compared: the record or the reading failed.
    unchecked: bool,
    /// The hooks folder, relative to the project, if it is inside it.
    hooks_in_tree: Option<String>,
}

/// What a `review.take` did to the main checkout.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Taken {
    /// Snapshots of the checkout from just before and just after.
    before: String,
    after: String,
    /// The files it wrote.
    paths: Vec<String>,
}

/// What a keep without a commit changed, so `review.undo_keep` can take
/// it back.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct Kept {
    /// The workspace base before the keep: the review compares from it again.
    base: String,
    /// A worker's copy into the project folder: snapshots of the folder
    /// from just before and just after, and the files it wrote.
    copied: Option<Taken>,
    /// The project's HEAD commit just after the keep: once a commit takes
    /// in a kept file, the keep can no longer be undone
    /// ([`end_committed_keeps`]). `None` when it could not be read.
    #[serde(default)]
    head: Option<String>,
}

/// Records what `session`'s review compares, creating its item. Direct
/// sessions call it with their baseline (task 3.F), workers when they start.
pub(crate) fn set_workspace(core: &Core, session: &SessionId, workspace: Workspace) {
    workspace_in(core, session, None, workspace);
}

/// Replaces what `session`'s review compares, hooks and config included:
/// its copy starts only now, from the project as it is now (a task that
/// waited for another's keep).
pub(super) fn restart_workspace(core: &Core, session: &SessionId, workspace: Workspace) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    if let Some(entry) = state
        .reviews
        .iter_mut()
        .rev()
        .find(|r| &r.session == session)
    {
        entry.workspace = workspace;
        orchestration.save(&state);
    }
}

/// The same for `session`'s copy of the linked repository `project`
/// (`docs/specs/multi-repo.md`): its item is that project's.
pub(super) fn set_linked_workspace(
    core: &Core,
    session: &SessionId,
    project: ProjectId,
    workspace: Workspace,
) {
    workspace_in(core, session, Some(project), workspace);
}

fn workspace_in(core: &Core, session: &SessionId, linked: Option<ProjectId>, workspace: Workspace) {
    let Ok((project, mode)) = core.sessions().find(session, |s| {
        let info = s.info();
        (info.project, info.mode)
    }) else {
        return;
    };
    let project = linked.unwrap_or(project);
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    if let Some(entry) = state
        .reviews
        .iter_mut()
        .rev()
        .find(|r| &r.session == session && r.project == project)
    {
        // A resumed session keeps what its hooks and config were when it
        // first started: what it changed since still shows.
        let git = entry.workspace.git.take().or(workspace.git);
        entry.workspace = Workspace { git, ..workspace };
        orchestration.save(&state);
        return;
    }
    state.reviews_made += 1;
    let id = ReviewId(format!("r{}", state.reviews_made));
    state.reviews.push(Entry {
        id,
        project,
        session: session.clone(),
        mode,
        workspace,
        state: ReviewState::Open,
        summary: None,
        requested: false,
        requested_tree: None,
        requests: 0,
        rejected: None,
        not_copied: Vec::new(),
        taken: None,
        decided: Vec::new(),
        decided_diffs: BTreeMap::new(),
        decided_git: None,
        pull_request: None,
        published_from: None,
        pending_push: None,
        agent_pushed: None,
        merging: None,
        wants: None,
        discarded: None,
        discards: BTreeSet::new(),
        check: None,
        updates: super::behind::Updates::default(),
        kept: None,
        kept_from: None,
        step: None,
        turns: Default::default(),
        ready_ms: None,
        ready_tick: 0,
        auto_kept: false,
        in_project: false,
        manual: false,
        asked_to_check: false,
        held: None,
        combining: Vec::new(),
        unreject: None,
        keys_fine: Vec::new(),
        keys_said: String::new(),
    });
    orchestration.save(&state);
}

/// `session` is at work (starting, working or waiting for an approval):
/// what it changes makes its items ready anew when it stops.
pub(super) fn turn_started(core: &Core, session: &SessionId) {
    let orchestration = core.orchestration_state();
    let new = orchestration.lock().turned.insert(session.clone());
    if new {
        super::parts::turn_started(core, session);
    }
}

/// `session`'s turn, or the session itself, ended: its open items wait for
/// the person from now (`ReviewItem::ready_ms`). An item already ready
/// that no turn touched since stays as ready as it was: stopping an idle
/// part changes nothing the person's words were about.
pub(super) fn waits_from_now(core: &Core, session: &SessionId) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let mut any = false;
    let turned = state.turned.remove(session);
    let mine = |r: &&mut Entry| &r.session == session && live(r.state);
    for entry in state.reviews.iter_mut().filter(mine) {
        if entry.ready_ms.is_some() && !turned {
            continue;
        }
        ready_now(entry);
        any = true;
    }
    if any {
        orchestration.save(&state);
    }
}

/// `entry` waits for the person from now.
fn ready_now(entry: &mut Entry) {
    entry.ready_ms = Some(agents::now_ms());
    entry.ready_tick = super::settle::tick();
}

/// Whether the person kept or discarded all of `entry`, with no replace
/// left to undo.
pub(super) fn all_decided(entry: &Entry) -> bool {
    matches!(entry.state, ReviewState::Approved | ReviewState::Rejected) && entry.taken.is_none()
}

/// [`super::tasks::clean_up`] after a decision on an item of `project`,
/// and the build output of a copy that stays:
/// for an item of a linked repository, the task's own project's too,
/// where its worker is listed.
async fn clean_up(core: &Core, project: ProjectId, session: SessionId) {
    // A worker that ended is done with once its work was decided: a long
    // run it left must not start it again.
    let ended = core
        .sessions()
        .find(&session, |s| s.status().is_ended())
        .unwrap_or(false);
    if ended {
        agents::long_runs::session_stopped(core, &session);
        agents::term_tools::session_stopped(core, &session);
        agents::debug::session_stopped(core, &session);
    }
    super::tasks::clean_up(core, &project).await;
    super::copies::drop_built(core, &session);
    if let Some(main) = super::repos::task_repos(core, &session).first()
        && *main != project
    {
        super::tasks::clean_up(core, main).await;
    }
}

/// Records the person's decision on `item` in the audit log, with the
/// files it covered: a partly kept item's without those it did not copy.
fn audit(core: &Core, item: &ReviewItem, action: ReviewAction) {
    let event = decision(item, action, None);
    crate::audit::record(core, &item.project, Some(&item.session), event);
}

/// The entry of a decision on `item`; `note`: the person's words, redacted.
fn decision(item: &ReviewItem, action: ReviewAction, note: Option<String>) -> AuditEvent {
    let partly = action == ReviewAction::PartlyApproved
        || (action == ReviewAction::CoordinatorKept && item.state == ReviewState::PartlyApproved);
    let files: Vec<String> = item
        .files
        .iter()
        .filter(|f| !(partly && item.not_copied.contains(&f.path)))
        .map(|f| f.path.clone())
        .collect();
    let more_files = files.len().saturating_sub(MAX_AUDIT_FILES);
    AuditEvent::ReviewDecided {
        review: item.id.clone(),
        action,
        files: files.into_iter().take(MAX_AUDIT_FILES).collect(),
        more_files,
        note,
    }
}

/// Every review item of `project`, read afresh (`review.list`).
async fn list(core: &Core, project: &ProjectId) -> Result<Vec<ReviewItem>> {
    // A worker across repositories shows its items in each of them
    // (`docs/specs/multi-repo.md`).
    let linked = super::repos::sessions_with(core, project);
    let mut others: BTreeSet<ProjectId> =
        linked.iter().flat_map(|(_, repos)| repos.clone()).collect();
    others.remove(project);
    follow_up(core, project).await;
    end_committed_keeps(core, project).await;
    for other in &others {
        follow_up(core, other).await;
    }
    super::publish::resume_polls(core, project);
    super::land::offline::resume(core, project);
    let entries: Vec<Entry> = core
        .orchestration_state()
        .lock()
        .reviews
        .iter()
        .rev()
        .filter(|r| &r.project == project || linked.iter().any(|(s, _)| s == &r.session))
        .cloned()
        .collect();
    let mut shown_entries = Vec::new();
    let mut items = Vec::new();
    for entry in entries {
        let item = item(core, &entry).await?;
        // An agent that changed nothing has nothing to review, though it
        // asked: its summary stays in its conversation.
        let empty = item.files.is_empty()
            && ((item.git_changes.is_empty() && !item.git_unchecked)
                || as_the_person(core, &entry));
        let shown = (entry.requested && !empty) || entry.state != ReviewState::Open;
        // A planted hook alone is a change to show, of an agent a sandbox
        // held.
        if shown || !empty {
            items.push(item);
            shown_entries.push(entry);
        }
    }
    super::behind::fill_all(core, &shown_entries, &mut items).await;
    Ok(items)
}

/// Whether `entry`'s agent works as the person, at Auto or above and never
/// held by a sandbox (as its runs reported): changed
/// git config or hooks alone are then nothing to review, as no sandbox
/// kept that agent from them, and the repository's config is the
/// person's and every task's. A task of nothing but those would wait in
/// Needs you for no one.
pub(super) fn as_the_person(core: &Core, entry: &Entry) -> bool {
    // Its runs as reported: one a sandbox held (before the person raised
    // its level) keeps what it planted on show.
    let unsandboxed = core
        .sessions()
        .find(&entry.session, |s| {
            s.info().sandbox_reported && !s.sandboxed_once()
        })
        .unwrap_or(false);
    unsandboxed && crate::agents::decides_at(core, &entry.session) >= Some(AccessLevel::Auto)
}

/// A changed file larger than this is answered with [`FileBody::TooLarge`],
/// as `fs.read_file` answers a project file.
const MAX_FILE_BYTES: u64 = 5 * 1024 * 1024;

pub(super) async fn handle(core: &Core, request: ReviewRequest) -> Result<Response> {
    let done = |(item, conflicts, restored): (ReviewItem, Vec<String>, Vec<String>)| {
        Response::Review(ReviewResponse::Done {
            item: Box::new(item),
            conflicts,
            restored,
        })
    };
    match request {
        ReviewRequest::List { project } => {
            core.project_store().get(&project)?;
            let state = core.orchestration_state();
            let items = state
                .lists()
                .read(&project, || list(core, &project))
                .await?;
            Ok(Response::Review(ReviewResponse::List(items)))
        }
        ReviewRequest::LastStep { id } => {
            let entry = find(core, &id)?;
            let from = super::step::required(core, &entry).await?;
            let (item, tree) = current(core, &entry).await?;
            let worktrees = core.worktrees();
            let dir = entry.workspace.dir.clone();
            let tree = match tree {
                Some(tree) => tree,
                None => worktrees.look(dir.clone()).await?,
            };
            let deltas = worktrees.diff(dir, from, tree).await?;
            let files = super::step::files(&item.files, deltas);
            Ok(Response::Review(ReviewResponse::LastStep { files }))
        }
        ReviewRequest::File { id, path } => {
            let entry = find(core, &id)?;
            let path = RelPath::parse(&path)?;
            let gone = || not_found(format!("{path} among the changes of review {}", id.0));
            if !live(entry.state) {
                return Err(gone());
            }
            // Only what the person reviews: a file the item changed, from
            // the tree its list was read from, never another file of the copy.
            let (item, tree) = current(core, &entry).await?;
            let changed = item
                .files
                .iter()
                .any(|f| f.path == path.as_str() && f.kind != ChangeKind::Deleted);
            if !changed {
                return Err(gone());
            }
            let worktrees = core.worktrees();
            let dir = entry.workspace.dir.clone();
            // A task in the project's folder may list its files without a tree.
            let tree = match tree {
                Some(tree) => tree,
                None => worktrees.look(dir.clone()).await?,
            };
            let file = worktrees
                .read(dir, tree, path.clone(), MAX_FILE_BYTES)
                .await?
                .ok_or_else(gone)?;
            let body = match file.bytes {
                Some(bytes) => FileBody::of(path.as_str(), bytes),
                None => FileBody::TooLarge,
            };
            Ok(Response::Review(ReviewResponse::File(FileContent {
                path: path.to_string(),
                size: file.size,
                mtime_ms: 0,
                body,
            })))
        }
        ReviewRequest::Diff {
            id,
            path,
            last_step,
        } => {
            let entry = find(core, &id)?;
            let path = RelPath::parse(&path)?;
            if !live(entry.state) && last_step {
                return Err(not_found(format!("an earlier step of review {}", id.0)));
            }
            if !live(entry.state) {
                let patch = entry.decided_diffs.get(path.as_str()).cloned();
                let patch = patch.ok_or_else(|| {
                    not_found(format!(
                        "the diff of {path} as it was decided (only small changes keep theirs)"
                    ))
                })?;
                return Ok(Response::Review(ReviewResponse::Diff {
                    path: path.to_string(),
                    patch,
                    fingerprint: None,
                }));
            }
            let mut ws = entry.workspace.clone();
            if last_step {
                ws.base = super::step::required(core, &entry).await?;
            }
            let worktrees = core.worktrees();
            if entry.mode == SessionMode::Direct {
                // From the tree the item was read from, which its
                // fingerprint names when it has protected files: the inbox
                // can tell a newer diff. Two trees also compare without
                // reading the working tree again.
                let (item, tree) = current(core, &entry).await?;
                if let Some(tree) = tree {
                    let patch = worktrees
                        .patches(ws.dir, ws.base, tree, vec![path.clone()])
                        .await?
                        .remove(path.as_str())
                        .unwrap_or_default();
                    return Ok(Response::Review(ReviewResponse::Diff {
                        path: path.to_string(),
                        patch,
                        fingerprint: item.fingerprint,
                    }));
                }
                let patch = worktrees.patch(ws.dir, ws.base, vec![path.clone()]).await?;
                return Ok(Response::Review(ReviewResponse::Diff {
                    path: path.to_string(),
                    patch,
                    fingerprint: None,
                }));
            }
            // Read with the item's fingerprint, from the same tree: the
            // inbox can tell a diff of newer files than it listed.
            let (_, fingerprint, tree) = shown(core, &entry).await?;
            let tree = tree.ok_or_else(|| conflict("the worker's files cannot be read"))?;
            let patch = worktrees
                .patches(ws.dir, ws.base, tree, vec![path.clone()])
                .await?
                .remove(path.as_str())
                .unwrap_or_default();
            Ok(Response::Review(ReviewResponse::Diff {
                path: path.to_string(),
                patch,
                fingerprint,
            }))
        }
        ReviewRequest::Approve {
            id,
            commit,
            fingerprint,
            include_protected,
        } => {
            let choice = Keep {
                commit,
                fingerprint,
                include_protected,
                auto: false,
                words: None,
            };
            Ok(done(keep(core, &id, choice).await?))
        }
        ReviewRequest::Reject { id } => Ok(done(discard(core, &id, None).await?)),
        ReviewRequest::Resolve { id } => {
            let entry = find(core, &id)?;
            if entry.state != ReviewState::PartlyApproved && entry.taken.is_none() {
                return Err(conflict(
                    "only a partly approved review, or a replace that can be undone, waits to be resolved",
                ));
            }
            let entry = update(core, &id, |e| {
                e.state = ReviewState::Approved;
                e.taken = None;
                e.kept = None;
            })?;
            end_keep_undo(core, &entry).await;
            clean_up(core, entry.project.clone(), entry.session.clone()).await;
            let resolved = item(core, &entry).await?;
            // The person settled what was left: the work counts as approved.
            audit(core, &resolved, ReviewAction::Approved);
            Ok(done((resolved, Vec::new(), Vec::new())))
        }
        ReviewRequest::Take {
            id,
            include_protected,
        } => {
            let outcome = take(core, &id, include_protected).await?;
            audit(core, &outcome.0, ReviewAction::Taken);
            prune(core, &outcome.0.project).await;
            clean_up(core, outcome.0.project.clone(), outcome.0.session.clone()).await;
            Ok(done(outcome))
        }
        ReviewRequest::UndoTake { id } => {
            let outcome = undo_take(core, &id).await?;
            audit(core, &outcome.0, ReviewAction::UndoneTake);
            prune(core, &outcome.0.project).await;
            Ok(done(outcome))
        }
        ReviewRequest::UndoKeep { id } => {
            let mut outcome = undo_keep(core, &id).await?;
            outcome.0 = in_hand(core, &id).await?;
            audit(core, &outcome.0, ReviewAction::UndoneKeep);
            super::after::decided(core, &outcome.0.session);
            prune(core, &outcome.0.project).await;
            Ok(done(outcome))
        }
        ReviewRequest::UndoReject { id } => {
            let mut outcome = undo_reject(core, &id).await?;
            outcome.0 = in_hand(core, &id).await?;
            audit(core, &outcome.0, ReviewAction::UndoneReject);
            Ok(done(outcome))
        }
        ReviewRequest::DiscardHunk {
            id,
            path,
            hunk,
            expected,
        } => {
            let (outcome, checked) =
                super::hunks::discard(core, &id, &path, hunk, expected).await?;
            audit(core, &outcome.0, ReviewAction::HunkDiscarded);
            checked?;
            Ok(done(outcome))
        }
        ReviewRequest::UndoDiscard { id, expected } => {
            let (outcome, checked) = super::hunks::undo(core, &id, expected).await?;
            audit(core, &outcome.0, ReviewAction::UndoneDiscard);
            checked?;
            Ok(done(outcome))
        }
        ReviewRequest::Comment { id, text, lines } => {
            let text = super::hunks::with_lines(&text, &lines)?;
            let quoted = commented_lines(core, &id, &lines).await;
            // Before the agent starts on it: Ovra must not keep it meanwhile.
            in_hand(core, &id).await?;
            comment(core, &id, text, quoted).await?;
            Ok(Response::Ok(OkResponse::Ok))
        }
        ReviewRequest::CheckLog { id } => {
            let entry = find(core, &id)?;
            let lines = super::check::log(core, &entry.session, &id)?;
            Ok(Response::Review(ReviewResponse::CheckLog { lines }))
        }
        ReviewRequest::RunCheck { id, command } => {
            let entry = find(core, &id)?;
            check_open(&entry)?;
            if super::tasks::cleaned(core, &entry.session) {
                return Err(conflict("this agent's copy was removed"));
            }
            match command {
                Some(seen) => super::check::allow(core, &entry, &seen).await?,
                None => super::check::start(core, &entry).await,
            }
            Ok(Response::Ok(OkResponse::Ok))
        }
        ReviewRequest::Warnings { id } => {
            let entry = find(core, &id)?;
            let warnings = super::warnings::of(core, &entry).await?;
            Ok(Response::Review(ReviewResponse::Warnings { warnings }))
        }
        ReviewRequest::KeyFine { id, path, line } => {
            let entry = find(core, &id)?;
            let fine = super::warnings::key_line(core, &entry, &path, line).await?;
            let fine = super::leaks::fine_key(&path, &fine);
            let entry = update(core, &id, |e| {
                if !e.keys_fine.contains(&fine) {
                    e.keys_fine.push(fine);
                }
            })?;
            // What only the key held, Ovra keeps now, as it would have.
            if entry.state == ReviewState::Open && entry.held.is_some() {
                super::auto_keep::consider(core, &entry.session);
            }
            Ok(Response::Ok(OkResponse::Ok))
        }
        ReviewRequest::AutoKeep => Ok(auto_keep_answer(
            !core.project_store().agent_settings()?.review_each,
        )),
        ReviewRequest::SetAutoKeep { on } => {
            crate::agents::change_settings(core.project_store(), |s| {
                s.review_each = !on;
                Ok(())
            })?;
            if on {
                super::auto_keep::all(core);
            } else {
                super::auto_keep::forget(core);
            }
            Ok(auto_keep_answer(on))
        }
        ReviewRequest::Update { id, conflicts } => {
            let done = super::behind::update(core, &id, conflicts).await?;
            // Its answer keeps `behind`, which only it and the list fill.
            in_hand(core, &id).await?;
            Ok(Response::Review(ReviewResponse::Updated {
                item: Box::new(done.item),
                files: done.files,
                conflicts: done.conflicts,
                written: done.written,
            }))
        }
    }
}

fn auto_keep_answer(on: bool) -> Response {
    Response::Review(ReviewResponse::AutoKeep { on })
}

/// The person took item `id` in hand: Ovra no longer keeps it for them
/// (`docs/specs/auto-keep.md`). Answers the item as it is now.
pub(super) async fn in_hand(core: &Core, id: &ReviewId) -> Result<ReviewItem> {
    // Taken in hand: only the person's words after this let the lead
    // settle it (`super::settle`).
    let entry = update(core, id, |e| {
        e.manual = true;
        e.ready_tick = super::settle::tick();
    })?;
    item(core, &entry).await
}

pub(super) fn find(core: &Core, id: &ReviewId) -> Result<Entry> {
    core.orchestration_state()
        .lock()
        .reviews
        .iter()
        .find(|r| &r.id == id)
        .cloned()
        .ok_or_else(|| not_found(format!("review {}", id.0)))
}

/// The session's latest review item in its own project; a worker across
/// repositories has more in the others ([`of_session_in`]).
pub(super) fn of_session(core: &Core, session: &SessionId) -> Option<Entry> {
    match own_project(core, session) {
        Some(project) => of_session_in(core, session, &project),
        // Not a worker and not kept: its latest item, as always.
        None => core
            .orchestration_state()
            .lock()
            .reviews
            .iter()
            .rev()
            .find(|r| &r.session == session)
            .cloned(),
    }
}

/// `session`'s own project: its task's for a worker, else its own as the
/// sessions know it; `None` if neither knows it.
fn own_project(core: &Core, session: &SessionId) -> Option<ProjectId> {
    let task = core
        .orchestration_state()
        .lock()
        .tasks
        .iter()
        .find(|t| t.has_session(session))
        .map(|t| t.project.clone());
    task.or_else(|| core.sessions().find(session, |s| s.info().project).ok())
}

/// The session's latest review item in `project`.
pub(super) fn of_session_in(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
) -> Option<Entry> {
    core.orchestration_state()
        .lock()
        .reviews
        .iter()
        .rev()
        .find(|r| &r.session == session && &r.project == project)
        .cloned()
}

/// `entry` is its session's item in the session's own project, not one of
/// a linked repository. Unknown sessions count as their own.
fn main_item(core: &Core, entry: &Entry) -> bool {
    own_project(core, &entry.session).is_none_or(|p| p == entry.project)
}

/// Whether an item of `session` waits for Keep or Discard (open, not a
/// pull request: that one is decided on the remote).
pub(super) fn waits_in(core: &Core, session: &SessionId) -> bool {
    core.orchestration_state()
        .lock()
        .reviews
        .iter()
        .any(|r| &r.session == session && r.state == ReviewState::Open)
}

/// Drops the open items of `session`, whose copy was removed: removal
/// waits until nothing in the copy needs a decision ([`settled`]), so
/// what is left open holds nothing to keep, and a Keep of it could only
/// fail on a folder that is gone. Nobody decided anything, so no record
/// stays: every reader then sees what it sees of a copy that went with
/// nothing to decide (no decision, `after` counts it discarded).
pub(super) fn close_removed(core: &Core, session: &SessionId) {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let mut dropped = Vec::new();
    state.reviews.retain(|r| {
        let open = &r.session == session && r.state == ReviewState::Open;
        if open {
            dropped.push((r.project.clone(), r.id.clone()));
        }
        !open
    });
    if dropped.is_empty() {
        return;
    }
    orchestration.save(&state);
    drop(state);
    for (project, id) in dropped {
        core.emit(ReviewEvent::Changed { project, id });
    }
}

/// The base of `session`'s last decision, if nothing of its work waits for
/// the person any more ([`settled_why`]). Unknown means no.
pub(super) async fn settled(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
) -> Option<String> {
    settled_why(core, session, project).await.ok()
}

/// [`settled`], or why not: the one rule both removal and the reasons
/// Clean up shows read (`copies::kept`). No item of it is partly approved
/// or has a keep or replace that can be undone, and its workspace has no
/// change since.
pub(super) async fn settled_why(
    core: &Core,
    session: &SessionId,
    project: &ProjectId,
) -> std::result::Result<String, KeptWhy> {
    let (held, latest) = {
        let state = core.orchestration_state();
        let state = state.lock();
        let mine = || {
            state
                .reviews
                .iter()
                .filter(|r| &r.session == session && &r.project == project)
        };
        // A replace that can still be undone keeps the worker's folder too.
        // A keep's undo does not: it lasts until a commit, and once the
        // task ended an undo puts the person's files back without it.
        // So does a push whose pull request did not open: Create pull
        // request goes on from it.
        (mine().find_map(held_why), mine().next_back().cloned())
    };
    if let Some(why) = held {
        return Err(why);
    }
    // Nothing of it was ever looked at: what it holds is unknown.
    let latest = latest.ok_or(KeptWhy::Changes)?;
    // Discarded work that can still be brought back keeps its copy.
    if undoable_reject(&latest) {
        return Err(KeptWhy::CanUndo);
    }
    // A published item's work is on the remote: what counts is what
    // changed since it was pushed.
    let base = match (&latest.state, &latest.published_from) {
        (ReviewState::Published, Some(from)) => from.clone(),
        _ => latest.workspace.base.clone(),
    };
    let worktrees = core.worktrees();
    match worktrees
        .changes(latest.workspace.dir.clone(), base.clone())
        .await
    {
        Ok(changes) if changes.is_empty() => Ok(base),
        Ok(_) => Err(KeptWhy::Changes),
        // A copy that is gone holds nothing to lose: what is left of it
        // (its record, git's note of it) goes too.
        Err(_) => {
            let looked = worktrees.look(latest.workspace.dir).await;
            match looked.is_err_and(|e| e.code == ErrorCode::NotFound) {
                true => Ok(base),
                false => Err(KeptWhy::Changes),
            }
        }
    }
}

/// The longest list of files a note or a report names.
const NAMED_FILES: usize = 12;

/// Which files went into the project, in Ovra's words, so a coordinator
/// reports what landed and nothing more.
fn files_line(files: impl Iterator<Item = String>) -> String {
    let files: Vec<String> = files.collect();
    if files.is_empty() {
        return "Nothing was copied into the project: it had no changes.".to_owned();
    }
    let more = files.len().saturating_sub(NAMED_FILES);
    let named: Vec<String> = files
        .iter()
        .take(NAMED_FILES)
        .map(|f| format!("`{f}`"))
        .collect();
    let more = if more > 0 {
        format!(" and {more} more")
    } else {
        String::new()
    };
    format!(
        "Copied into the project, {} in all: {}{more}",
        files.len(),
        named.join(", ")
    )
}

/// The files the person kept of `session`'s work, in the order they were
/// decided: what went into the project, without those not copied.
pub(super) fn kept_files(core: &Core, session: &SessionId) -> Vec<String> {
    let state = core.orchestration_state();
    let state = state.lock();
    let mut out: Vec<String> = Vec::new();
    for entry in state.reviews.iter().filter(|r| &r.session == session) {
        if !matches!(
            entry.state,
            ReviewState::Approved | ReviewState::PartlyApproved
        ) {
            continue;
        }
        for file in &entry.decided {
            if !entry.not_copied.contains(&file.path) && !out.contains(&file.path) {
                out.push(file.path.clone());
            }
        }
    }
    out
}

/// Whether `session`'s work waits for the person in Reviews: an item of it
/// is partly kept, or its latest item is open with changes.
pub(crate) async fn waits_for_review(core: &Core, session: &SessionId) -> bool {
    review_wait(core, session).await.is_some()
}

/// What of `session`'s work waits for the person in Reviews.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReviewWait {
    /// Changes to keep or discard.
    Changes,
    /// An open item whose copy cannot be read (removed outside Ovra):
    /// Reviews still shows it, and it waits for a decision (redo or
    /// discard) that Keep cannot give. Once it counted as nothing (owner,
    /// 2026-12-14): the Coordinator and the task's state said done while
    /// the person saw "Ready for review", so "deal with it yourself" became
    /// a new task instead of going to the task that waits.
    Unreadable,
}

/// Why `session`'s work waits for the person in Reviews, by the same item
/// Reviews shows: one rule for the list, the task's state and the
/// Coordinator's facts.
pub(crate) async fn review_wait(core: &Core, session: &SessionId) -> Option<ReviewWait> {
    let (partial, latest) = {
        let state = core.orchestration_state();
        let state = state.lock();
        let mine = || state.reviews.iter().filter(|r| &r.session == session);
        let partial = mine().any(|r| r.state == ReviewState::PartlyApproved);
        (partial, mine().next_back().cloned())
    };
    if partial {
        return Some(ReviewWait::Changes);
    }
    let latest = latest.filter(|r| r.state == ReviewState::Open)?;
    // A copy Ovra removed itself (nothing in it to lose) or has not made
    // yet: Reviews shows nothing of it (`current`), so nothing waits.
    if super::tasks::cleaned(core, session) || super::prepare::unmade(core, session) {
        return None;
    }
    let ws = latest.workspace;
    let worktrees = core.worktrees();
    match worktrees.changes(ws.dir.clone(), ws.base).await {
        Ok(changes) if changes.is_empty() => None,
        Ok(_) => Some(ReviewWait::Changes),
        // Gone, as `settled_why` tells it; a passing git error says nothing.
        Err(_) => worktrees
            .look(ws.dir)
            .await
            .is_err_and(|e| e.code == ErrorCode::NotFound)
            .then_some(ReviewWait::Unreadable),
    }
}

/// The folder an open review item of `project` compares, for a second
/// opinion to read (`docs/specs/second-opinion.md`), and whether it is a
/// worker's own worktree. Refused for a decided item, another project's,
/// or a worker's copy that was already removed.
pub(crate) fn review_folder(
    core: &Core,
    project: &ProjectId,
    id: &ReviewId,
) -> Result<(PathBuf, bool)> {
    let entry = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .reviews
            .iter()
            .find(|r| &r.id == id && &r.project == project)
            .cloned()
            .ok_or_else(|| not_found(format!("review {}", id.0)))?
    };
    if !live(entry.state) || super::tasks::cleaned(core, &entry.session) {
        return Err(conflict("a second opinion reads only an open review item"));
    }
    Ok((entry.workspace.dir, entry.mode == SessionMode::Isolated))
}

/// Changes `id`'s entry and tells clients.
pub(super) fn update(core: &Core, id: &ReviewId, f: impl FnOnce(&mut Entry)) -> Result<Entry> {
    let entry = update_unseen(core, id, f)?;
    core.emit(ReviewEvent::Changed {
        project: entry.project.clone(),
        id: id.clone(),
    });
    Ok(entry)
}

/// [`update`] for what the person never sees (what the lead was told):
/// no `review.changed`.
pub(super) fn update_unseen(
    core: &Core,
    id: &ReviewId,
    f: impl FnOnce(&mut Entry),
) -> Result<Entry> {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    let entry = state
        .reviews
        .iter_mut()
        .find(|r| &r.id == id)
        .ok_or_else(|| not_found(format!("review {}", id.0)))?;
    f(entry);
    let entry = entry.clone();
    orchestration.save(&state);
    Ok(entry)
}

/// Whether `tree` (a snapshot of an open item's workspace) holds a
/// protected change, or the workspace's git settings changed: what a new
/// agent must not read before the person did (`docs/specs/task-after-task.md`).
pub(super) async fn protected_at(core: &Core, entry: &Entry, tree: &String) -> Result<bool> {
    let (files, _, _) = read(core, entry, Some(tree), false).await?;
    Ok(files.iter().any(|f| f.protected) || !git_seen(core, entry).await.changes.is_empty())
}

pub(super) async fn item(core: &Core, entry: &Entry) -> Result<ReviewItem> {
    Ok(current(core, entry).await?.0)
}

/// The entry's item, and for an open item the tree its files were read
/// from.
async fn current(core: &Core, entry: &Entry) -> Result<(ReviewItem, Option<String>)> {
    let (mut files, mut fingerprint, tree) = if !live(entry.state) {
        (entry.decided.clone(), None, None)
    } else if super::tasks::cleaned(core, &entry.session)
        || super::prepare::unmade(core, &entry.session)
    {
        // Removed only once nothing in it changed or every change was in
        // the project's folder (`clean_up`), or not made yet: it waits for disk space or for another task's keep.
        (Vec::new(), None, None)
    } else {
        shown(core, entry).await?
    };
    let git = match &entry.decided_git {
        Some(git) if !live(entry.state) => git.clone(),
        _ => git_seen(core, entry).await,
    };
    mark_hooks(&mut files, git.hooks_in_tree.as_deref());
    if entry.mode == SessionMode::Direct
        && let Some(tree) = &tree
    {
        let ws = &entry.workspace;
        fingerprint =
            protected_fingerprint(core.worktrees(), &ws.dir, &ws.base, &files, tree).await;
    }
    let checking = entry.state == ReviewState::Open
        && super::checker::running(&core.orchestration_state().lock(), &entry.id);
    let item = ReviewItem {
        checking,
        task_repos: super::repos::task_repos(core, &entry.session).into(),
        id: entry.id.clone(),
        project: entry.project.clone(),
        session: entry.session.clone(),
        mode: entry.mode,
        state: entry.state,
        summary: entry.summary.clone(),
        ready_ms: entry.ready_ms,
        files,
        can_undo: (entry.mode == SessionMode::Direct
            && entry.state == ReviewState::Rejected
            && core.sessions().direct.can_undo(&entry.session))
            || (undoable_reject(entry) && !super::tasks::cleaned(core, &entry.session)),
        not_copied: entry.not_copied.clone(),
        can_undo_take: entry.taken.is_some(),
        can_undo_discard: entry.discarded.is_some() && live(entry.state),
        can_undo_keep: entry.kept.is_some()
            && entry.taken.is_none()
            && entry.pull_request.is_none()
            && (entry.mode != SessionMode::Direct
                || core.sessions().direct.can_undo_keep(&entry.session)),
        can_publish_kept: entry.kept_from.is_some()
            && entry.pull_request.is_none()
            && entry.state == ReviewState::Approved
            && !super::tasks::cleaned(core, &entry.session),
        fingerprint,
        git_changes: git.changes,
        git_unchecked: git.unchecked,
        pull_request: entry.pull_request.clone().map(Box::new),
        // The check runs in the main repository's copy only.
        check: if main_item(core, entry) {
            super::check::view(core, entry, tree.as_ref()).await
        } else {
            None
        },
        behind: None,
        last_step: super::step::base(core, entry).await.is_some(),
        auto_kept: entry.auto_kept && !live(entry.state),
        in_project: entry.in_project && !live(entry.state),
        held: entry
            .held
            .clone()
            .filter(|_| entry.state == ReviewState::Open && !entry.manual),
        commit: entry.wants.as_ref().map(|w| w.commit.clone()),
        push: entry.wants.as_ref().is_some_and(|w| w.push),
    };
    Ok((item, tree))
}

/// Marks the files in the hooks folder git uses, when it is inside the
/// tree, as protected.
fn mark_hooks(files: &mut [FileChange], hooks_in_tree: Option<&str>) {
    let Some(hooks) = hooks_in_tree else { return };
    for file in files {
        let paths = std::iter::once(&file.path).chain(&file.from);
        file.protected |= paths.into_iter().any(|p| inside(p, hooks));
    }
}

/// What keeping a direct item's files needs: the person's choice for its
/// protected files, bound to the version they saw.
#[derive(Debug, Default)]
pub(super) struct Guard {
    /// The person chose to keep the protected files.
    pub(super) include_protected: bool,
    /// The `ReviewItem::fingerprint` the person reviewed.
    pub(super) reviewed: Option<String>,
    /// The hooks folder inside the tree, if git uses one (`GitSeen`).
    pub(super) hooks_in_tree: Option<String>,
    /// The base the item's fingerprint is read against.
    pub(super) base: String,
}

impl Guard {
    /// Marks `files`, read from `tree` of `dir`, and refuses them if a
    /// protected one is not included or not as the person saw it.
    pub(super) async fn admit(
        &self,
        worktrees: &dyn Worktrees,
        dir: &Path,
        files: &mut [FileChange],
        tree: Option<&String>,
    ) -> Result<()> {
        mark_hooks(files, self.hooks_in_tree.as_deref());
        if !self.include_protected {
            return super::direct::protected_refused(files);
        }
        if !files.iter().any(|f| f.protected) {
            return Ok(());
        }
        let now = match tree {
            Some(tree) => protected_fingerprint(worktrees, dir, &self.base, files, tree).await,
            None => None,
        };
        if now.is_none() || now != self.reviewed {
            return Err(conflict(
                "the protected files changed since you looked at them; review them again",
            ));
        }
        Ok(())
    }
}

/// A direct item's protected files as read from `tree`: SHA-256 over each
/// one's path, old path, kind and content version. `None` without
/// protected files, or when their versions cannot be read.
async fn protected_fingerprint(
    worktrees: &dyn Worktrees,
    dir: &Path,
    base: &str,
    files: &[FileChange],
    tree: &str,
) -> Option<String> {
    let guarded: Vec<&FileChange> = files.iter().filter(|f| f.protected).collect();
    if guarded.is_empty() {
        return None;
    }
    let deltas = worktrees
        .diff(dir.to_owned(), base.to_owned(), tree.to_owned())
        .await
        .ok()?;
    let mut hash = Sha256::new();
    hash.update(b"ovra-review-direct-v1\0");
    for f in guarded {
        // A file the diff does not show cannot be pinned to a version.
        let version = &deltas.iter().find(|d| d.path == f.path)?.version;
        let from = f.from.as_deref().unwrap_or("");
        for part in [f.path.as_str(), from, kind_name(f.kind), version.as_str()] {
            hash.update(part.as_bytes());
            hash.update(b"\0");
        }
    }
    Some(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// What changed in the project's hooks and config since the session
/// started. Read from the project, never through a worker's worktree,
/// whose `.git` file the worker could point elsewhere; hooks and config
/// are shared anyway.
async fn git_seen(core: &Core, entry: &Entry) -> GitSeen {
    let unchecked = GitSeen {
        unchecked: true,
        ..GitSeen::default()
    };
    let Some(seen) = &entry.workspace.git else {
        return unchecked;
    };
    let Ok(root) = core.root(&entry.project) else {
        return unchecked;
    };
    let Ok(now) = core.worktrees().git_files(root).await else {
        return unchecked;
    };
    let mut changes: Vec<GitFileChange> = now
        .files
        .iter()
        .filter_map(|(path, version)| {
            let kind = match seen.get(path) {
                None => ChangeKind::Added,
                Some(was) if !GitFiles::same(was, version) => ChangeKind::Modified,
                Some(_) => return None,
            };
            Some(GitFileChange {
                path: path.clone(),
                kind,
            })
        })
        .collect();
    changes.extend(
        seen.keys()
            .filter(|p| !now.files.contains_key(*p))
            .map(|path| GitFileChange {
                path: path.clone(),
                kind: ChangeKind::Deleted,
            }),
    );
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    GitSeen {
        changes,
        unchecked: false,
        hooks_in_tree: now.hooks_in_tree,
    }
}

/// Whether `path` is `folder` or inside it, ignoring case.
fn inside(path: &str, folder: &str) -> bool {
    let (path, folder) = (path.to_lowercase(), folder.to_lowercase());
    path == folder || path.starts_with(&format!("{folder}/"))
}

/// The paths `entry` changed: as the person decided them, else as they
/// are now; none when they cannot be read (a copy that is gone).
pub(super) async fn changed_paths(core: &Core, entry: &Entry) -> Vec<String> {
    if !entry.decided.is_empty() {
        return entry.decided.iter().map(|f| f.path.clone()).collect();
    }
    files(core, entry)
        .await
        .map(|files| files.into_iter().map(|f| f.path).collect())
        .unwrap_or_default()
}

/// The entry's changed files as they are now.
pub(super) async fn files(core: &Core, entry: &Entry) -> Result<Vec<FileChange>> {
    Ok(listed(core, entry, None).await?.0)
}

/// What [`listed`] found: the files, a worker's fingerprint of them
/// (`ReviewItem::fingerprint`), and the tree they were read from.
pub(super) type Listed = (Vec<FileChange>, Option<String>, Option<String>);

/// The entry's changed files as they are in `at` (a snapshot of its
/// workspace), or else as they are now.
pub(super) async fn listed(core: &Core, entry: &Entry, at: Option<&String>) -> Result<Listed> {
    read(core, entry, at, false).await
}

/// [`listed`] as it is now, for showing only: it may come from a look
/// kept since nothing changed ([`super::looks`]). Nothing that decides
/// reads this.
async fn shown(core: &Core, entry: &Entry) -> Result<Listed> {
    read(core, entry, None, true).await
}

async fn read(core: &Core, entry: &Entry, at: Option<&String>, show: bool) -> Result<Listed> {
    let ws = &entry.workspace;
    let looks = core.orchestration_state().looks();
    if entry.mode == SessionMode::Direct
        && let Ok((files, tree)) = core
            .sessions()
            .direct
            .files_at(&entry.session, show.then_some(&**looks))
            .await
    {
        return Ok((files, None, tree));
    }
    let worktrees = core.worktrees();
    // One reading of the workspace, so the files, their fingerprint and
    // whatever is copied or shown from `tree` are the same version.
    let tree = match at {
        Some(at) => at.clone(),
        None if show => looks.shown(worktrees, &ws.dir).await?,
        None => worktrees.look(ws.dir.clone()).await?,
    };
    let mut deltas = worktrees
        .diff(ws.dir.clone(), ws.base.clone(), tree.clone())
        .await?;
    // A pod may still hold the sandbox's placeholders in a worker's
    // worktree: never a change to keep.
    deltas.retain(|d| !protected::is_placeholder(d));
    // Only a worker's files wait for the direct session. A direct item asking
    // this would recurse into itself through `direct_touched`.
    let touched = if entry.mode == SessionMode::Direct {
        BTreeSet::new()
    } else {
        direct_touched(core, &entry.project).await
    };
    let fingerprint =
        (entry.mode == SessionMode::Isolated).then(|| fingerprint(&ws.base, &deltas, &touched));
    let files = deltas
        .into_iter()
        .map(|d| FileChange {
            blocked: waits(&d, &touched),
            protected: protected::changes(&d.path, d.from.as_deref()),
            // Nobody but the worker writes its worktree. A direct session
            // no longer tracked (decided) vouches for nothing.
            by: if entry.mode == SessionMode::Direct {
                ChangedBy::Outside
            } else {
                ChangedBy::Agent
            },
            path: d.path,
            kind: d.kind,
            from: d.from,
            additions: d.additions,
            deletions: d.deletions,
        })
        .collect();
    Ok((files, fingerprint, Some(tree)))
}

/// Whether a worker's change waits for the direct session: it touched the
/// file, or the old path of a rename.
fn waits(d: &Delta, touched: &BTreeSet<String>) -> bool {
    std::iter::once(&d.path)
        .chain(&d.from)
        .any(|p| touched.contains(p))
}

/// SHA-256 over the base and each changed file's path, old path, kind,
/// content version and whether it waits for the direct session: whatever
/// differs in what the person would see, or in what approve would copy,
/// changes it.
fn fingerprint(base: &str, deltas: &[Delta], waiting: &BTreeSet<String>) -> String {
    let mut hash = Sha256::new();
    hash.update(b"ovra-review-v1\0");
    hash.update(base.as_bytes());
    hash.update(b"\0");
    for d in deltas {
        let from = d.from.as_deref().unwrap_or("");
        let waits = if waits(d, waiting) { "waits" } else { "" };
        for part in [
            d.path.as_str(),
            from,
            kind_name(d.kind),
            d.version.as_str(),
            waits,
        ] {
            hash.update(part.as_bytes());
            hash.update(b"\0");
        }
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => "added",
        ChangeKind::Modified => "modified",
        ChangeKind::Deleted => "deleted",
        ChangeKind::Renamed => "renamed",
    }
}

/// Files the direct session of `project` changed and nobody has approved or
/// rejected yet; workers' changes to them wait (ADR 0005).
pub(super) async fn direct_touched(core: &Core, project: &ProjectId) -> BTreeSet<String> {
    let open: Vec<Entry> = core
        .orchestration_state()
        .lock()
        .reviews
        .iter()
        .filter(|r| {
            &r.project == project && r.mode == SessionMode::Direct && r.state == ReviewState::Open
        })
        .cloned()
        .collect();
    let mut touched = BTreeSet::new();
    for entry in open {
        for file in Box::pin(files(core, &entry)).await.unwrap_or_default() {
            if file.by != ChangedBy::Outside {
                touched.extend(std::iter::once(file.path).chain(file.from));
            }
        }
    }
    touched
}

/// Refused while a `merge`'s conflict markers are in the worktree: those
/// files are another branch's, not the worker's work.
pub(super) fn no_merge_waits(entry: &Entry) -> Result<()> {
    match entry.merging {
        Some(_) => Err(conflict(
            "a merge's conflicts are in the worktree until the agent's turn ends (agent: \
             resolve them and call merge with resolved: true)",
        )),
        None => Ok(()),
    }
}

pub(super) fn check_open(entry: &Entry) -> Result<()> {
    match entry.state {
        // Keep and discard stay possible for a published item.
        ReviewState::Open | ReviewState::Published => Ok(()),
        _ => Err(conflict(
            "the review is already decided; a comment continues the agent, and its next changes open a new item",
        )),
    }
}

/// Every path of `files`, the old path of a rename too: approving a rename
/// deletes the old file, rejecting it brings the old file back.
fn rel_paths(files: &[FileChange]) -> Result<Vec<RelPath>> {
    let mut paths: Vec<&str> = files
        .iter()
        .flat_map(|f| std::iter::once(f.path.as_str()).chain(f.from.as_deref()))
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths.into_iter().map(RelPath::parse).collect()
}

/// A Keep: the person's `review.approve`, Ovra's for them (`auto`,
/// `docs/specs/auto-keep.md`), or the task's coordinator's on the person's
/// own `words` (`super::settle`).
pub(super) struct Keep {
    pub(super) commit: Option<String>,
    pub(super) fingerprint: Option<String>,
    pub(super) include_protected: bool,
    pub(super) auto: bool,
    pub(super) words: Option<String>,
}

/// Keeps item `id`'s changes as `choice` says, records it and tells the
/// task's coordinator.
pub(super) async fn keep(
    core: &Core,
    id: &ReviewId,
    choice: Keep,
) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let Keep {
        commit,
        fingerprint,
        include_protected,
        auto,
        words,
    } = choice;
    // One write to a project's folder at a time (`Claim`): a second Keep
    // waits for the first and then reads the item and the folder again.
    let _claim = Claim::take(core, &find(core, id)?.project).await;
    if auto {
        // Read again under the lock: the person may have taken it in hand
        // while Ovra looked.
        let state = core.orchestration_state();
        let guard = state.lock();
        let ready = guard
            .reviews
            .iter()
            .find(|r| &r.id == id)
            .is_some_and(|e| super::auto_keep::waits_for_nobody(&guard, e));
        if !ready {
            return Err(conflict("the person took this review in hand"));
        }
    }
    // Read again under the claim, as for Ovra's own keep: the person may
    // have taken it in hand, or changed the project's folder (an Undo of
    // the Keep that put the work there) since Ovra looked.
    if words.as_deref() == Some(IN_PROJECT) {
        if find(core, id)?.manual {
            return Err(conflict("the person took this review in hand"));
        }
        if !super::landed::still(core, &find(core, id)?).await {
            return Err(conflict("its work is no longer all in the project"));
        }
    }
    // A check still running must not touch files being applied;
    // it runs in the main repository's copy only.
    let entry = find(core, id)?;
    // The person's Keep of work that is kept already (Ovra closed it as in
    // the project while the Keep waited, or a second press) is done: what
    // they asked for holds, and nothing is copied twice.
    if !auto && words.is_none() && entry.state == ReviewState::Approved {
        return Ok((self::item(core, &entry).await?, Vec::new(), Vec::new()));
    }
    if main_item(core, &entry) {
        super::check::forget(core, &entry.session);
    }
    // A part of a split task merges with what the project holds
    // now, only once Keep's own checks that write nothing passed.
    check_open(&entry)?;
    no_merge_waits(&entry)?;
    let marked = super::behind::still_combining(core, &entry).await?;
    if !marked.is_empty() {
        return Err(conflict(format!(
            "these files still hold conflict markers; its agent combines them first: {}",
            marked.join(", ")
        )));
    }
    super::after::may_keep(core, &entry.session)?;
    // The check before Keep reads these changes (ADR 0033).
    if super::checker::running(&core.orchestration_state().lock(), id) {
        return Err(conflict(
            "the check before Keep is still reading these changes; Keep them when it ends",
        ));
    }
    if commit.as_deref().is_some_and(|m| m.trim().is_empty()) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the commit message is empty",
        ));
    }
    // A task that lands as a pull request (ADR 0045): the work goes on
    // its branch, and the person's folder is not written.
    if words.as_deref() != Some(IN_PROJECT)
        && let Some(landing) = super::land::wanted(core, &entry).await?
    {
        let keep = Landed {
            fingerprint,
            include_protected,
            auto,
            words,
        };
        return land(core, &entry, landing, keep).await;
    }
    // "After Keep: Commit" in the Coordinator's More settings commits what
    // a Keep without a message of its own takes in.
    let wants = entry.wants.clone();
    // Work already in the project was put there by someone else: its
    // close records a decision and commits nothing in the part's name.
    let landed = words.as_deref() == Some(IN_PROJECT);
    let commit = commit
        .or_else(|| wants.as_ref().map(|w| w.commit.clone()))
        .or_else(|| after_keep_commit(core, &entry))
        .filter(|_| !landed);
    let push_after = commit.is_some() && wants.is_some_and(|w| w.push);
    let reviewed = super::behind::merge_for_keep(core, id, fingerprint, include_protected, false)
        .await?
        .fingerprint();
    let choice = Approval {
        commit,
        reviewed,
        include_protected,
    };
    let (mut item, conflicts, merged) = approve(core, id, choice).await?;
    let partly = item.state == ReviewState::PartlyApproved;
    if auto || item.auto_kept {
        let entry = update(core, id, |e| e.auto_kept = auto)?;
        item = self::item(core, &entry).await?;
    }
    // A close that copied nothing has nothing to take back: the person's
    // Undo stays with their own last Keep.
    if landed && !partly {
        let entry = update(core, id, |e| {
            e.kept = None;
            e.in_project = true;
        })?;
        item = self::item(core, &entry).await?;
    }
    let action = match (auto, partly) {
        (_, true) => ReviewAction::PartlyApproved,
        (true, false) => ReviewAction::AutoKept,
        (false, false) => ReviewAction::Approved,
    };
    let by = match &words {
        Some(words) if words == IN_PROJECT => {
            audit(core, &item, action_if_whole(partly));
            "closed by Ovra: every change of it was already in the project, so nothing was copied"
        }
        Some(words) if words == LEAD_ALONE => {
            audit(core, &item, ReviewAction::CoordinatorKept);
            "kept by you, as the task's level lets you decide (the person can undo it)"
        }
        Some(words) => {
            on_words(core, &item, ReviewAction::CoordinatorKept, words).await;
            "kept by you on the person's words (the person can undo it)"
        }
        None => {
            audit(core, &item, action);
            if auto {
                "kept by Ovra, as the person's setting keeps work that is ready and passes its check (the person can undo it)"
            } else {
                "approved by the person"
            }
        }
    };
    // "After Keep: Push" or "Pull request", from the worker's copy while
    // it is still there: only a full Keep, of work in a copy of its own.
    // An item with a pull request already is the person's to update.
    // Work that was in the project already was published there, if at all.
    let own_copy = entry.mode != SessionMode::Direct
        && item.pull_request.is_none()
        && words.as_deref() != Some(IN_PROJECT);
    let mut sent = None;
    if let Some(open) = after_keep_publish(core, &entry).filter(|_| !partly && own_copy) {
        sent = Some(super::publish::after_keep(core, id, open, include_protected).await);
    }
    prune(core, &item.project).await;
    clean_up(core, item.project.clone(), item.session.clone()).await;
    let mut copied = files_line(
        item.files
            .iter()
            .map(|f| f.path.clone())
            .filter(|p| !item.not_copied.contains(p)),
    );
    // So the coordinator can say the tests ran, not that nobody re-ran them.
    if let Some(check) = item
        .check
        .as_ref()
        .filter(|c| c.state == ReviewCheckState::Passed && !c.stale)
    {
        copied.push_str(&format!(
            " The project's check `{}` passed on these files.",
            check.command
        ));
    }
    let what = if partly {
        format!(
            "had its work {by}, except files the person had changed too, that wait for the direct session, or protected files the person did not include: those were not copied and wait for the person. {copied}{} Never ask the person to copy or merge files with git: to bring the rest in, start a worker on the project as it is now to redo those changes, or let the person choose a version in the review.",
            if merged {
                " Ovra merged in what git could merge cleanly."
            } else {
                ""
            }
        )
    } else if conflicts.is_empty() {
        format!("had its work {by}. {copied}")
    } else {
        format!("had its work {by}; files they had changed too keep their version. {copied}")
    };
    // What After Keep did, so the coordinator never asks for it again.
    let what = match sent {
        Some(sent) => format!(
            "{}. {}",
            what.trim_end_matches('.'),
            sent.trim_end_matches('.')
        ),
        None => what,
    };
    super::tasks::tell_coordinator(core, &item.session, &what);
    // The push the agent's `request_review` asked for, once Keep committed.
    if push_after && !partly && own_copy {
        super::push::after_keep(core, id);
    }
    super::after::decided(core, &item.session);
    super::after::kept(core, &item.project).await;
    Ok((item, conflicts, Vec::new()))
}

/// A Keep that lands on the task's pull request: what of [`Keep`] it uses.
/// Kept with the task while its push waits for the network.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Landed {
    pub(super) fingerprint: Option<String>,
    pub(super) include_protected: bool,
    pub(super) auto: bool,
    pub(super) words: Option<String>,
}

impl Landed {
    /// The Keep it is, to try again.
    pub(super) fn again(self) -> Keep {
        Keep {
            commit: None,
            fingerprint: self.fingerprint,
            include_protected: self.include_protected,
            auto: self.auto,
            words: self.words,
        }
    }
}

/// Lands item `entry`'s work on its task's pull request, records the Keep
/// as [`keep`] would and tells the task's coordinator.
async fn land(
    core: &Core,
    entry: &Entry,
    landing: super::land::Landing,
    keep: Landed,
) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    // The same rule auto-keep holds by, for every Keep that is Ovra's
    // own: one that waited for the network, the lead settling alone.
    let ovras = keep.auto || keep.words.as_deref() == Some(LEAD_ALONE);
    if ovras && !super::land::ovra_may_push(core, entry, &landing) {
        // The bar says why, as when auto-keep holds it.
        if keep.auto {
            let _ = update(core, &entry.id, |e| {
                e.held = Some(crate::protocol::review::Held::Push);
            });
        }
        return Err(conflict(
            "Ovra does not push this task's pull request by itself here; the person's Keep \
             pushes it",
        ));
    }
    let task = super::tasks::of_worker(core, &entry.session).map(|t| t.id);
    let taken = super::land::take(
        core,
        entry,
        landing,
        keep.fingerprint.clone(),
        keep.include_protected,
    )
    .await;
    // No network: the Keep waits with the task and goes out by itself.
    let pr = match (taken, task) {
        (Ok(pr), task) => {
            if let Some(task) = &task {
                super::land::offline::done(core, task, &entry.id);
            }
            pr
        }
        (Err(e), Some(task)) if e.code == ErrorCode::Offline => {
            super::land::offline::wait(core, &task, &entry.id, keep);
            return Err(ProtocolError::new(
                ErrorCode::Offline,
                "Could not reach the remote to push this Keep: Ovra pushes it by itself once \
                 the network is back",
            ));
        }
        (Err(e), _) => return Err(e),
    };
    let Landed { auto, words, .. } = keep;
    let entry = update(core, &entry.id, |e| e.auto_kept = auto)?;
    let item = self::item(core, &entry).await?;
    let by = match &words {
        Some(words) if words == LEAD_ALONE => {
            audit(core, &item, ReviewAction::CoordinatorKept);
            "kept by you, as the task's level lets you decide"
        }
        Some(words) => {
            on_words(core, &item, ReviewAction::CoordinatorKept, words).await;
            "kept by you on the person's words"
        }
        None if auto => {
            audit(core, &item, ReviewAction::AutoKept);
            "kept by Ovra, as the person's setting keeps work that is ready and passes its check"
        }
        None => {
            audit(core, &item, ReviewAction::Approved);
            "approved by the person"
        }
    };
    let what = format!("had its work {by}. {}", super::land::said(&pr));
    super::tasks::tell_coordinator(core, &item.session, &what);
    super::after::decided(core, &item.session);
    // Parts held only for this first push go on by themselves now.
    for session in held_for_push(core, &item.session) {
        super::auto_keep::consider(core, &session);
    }
    Ok((item, Vec::new(), Vec::new()))
}

/// Sessions of the other open items of `session`'s task that Ovra held
/// only for the task's first push (`Held::Push`).
fn held_for_push(core: &Core, session: &SessionId) -> Vec<SessionId> {
    let state = core.orchestration_state();
    let guard = state.lock();
    let Some(task) = guard.tasks.iter().find(|t| t.has_session(session)) else {
        return Vec::new();
    };
    guard
        .reviews
        .iter()
        .filter(|r| &r.session != session && task.has_session(&r.session))
        .filter(|r| r.state == ReviewState::Open)
        .filter(|r| r.held == Some(crate::protocol::review::Held::Push))
        .map(|r| r.session.clone())
        .collect()
}

/// A project whose folder a Keep, a Replace or their Undo writes now:
/// each reads the folder and then writes it, so two at once would act on
/// what the other is changing (Ovra closing work as already in the project
/// while the person's Undo took it out put it back). The holder keeps it
/// until it returns; another waits for it.
struct Claim<'a> {
    core: &'a Core,
    project: ProjectId,
}

impl<'a> Claim<'a> {
    /// The claim on `project`'s folder, once nothing else holds it.
    async fn take(core: &'a Core, project: &ProjectId) -> Self {
        loop {
            let ended = {
                let mut state = core.orchestration_state().lock();
                if state.writing.insert(project.clone()) {
                    return Self {
                        core,
                        project: project.clone(),
                    };
                }
                state.write_ended.clone()
            };
            let mut wait = std::pin::pin!(ended.notified());
            // Listening before the second look, so an end in between is heard.
            wait.as_mut().enable();
            if !core.orchestration_state().lock().writing.contains(project) {
                continue;
            }
            wait.await;
        }
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        let mut state = self.core.orchestration_state().lock();
        state.writing.remove(&self.project);
        state.write_ended.notify_waiters();
    }
}

/// The longest commit message line Ovra writes for "After Keep".
const AFTER_KEEP_TITLE: usize = 72;

/// The commit message of a Keep when the project's More settings say
/// "After Keep: Commit": the summary's `Done:` line, else its first line.
fn after_keep_commit(core: &Core, entry: &Entry) -> Option<String> {
    use crate::protocol::team::AfterKeep;
    let settings = core.project_store().agent_settings().ok()?;
    let after = settings.more.get(&entry.project).map(|m| m.after_keep)?;
    if after == AfterKeep::Nothing {
        return None;
    }
    let summary = entry.summary.as_deref().unwrap_or("");
    let lines = || summary.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines()
        .find_map(|l| l.strip_prefix("Done:").map(str::trim))
        .filter(|l| !l.is_empty())
        .or_else(|| lines().next())
        .unwrap_or("Keep the agent's changes");
    let line: String = line
        .chars()
        .filter(|c| !c.is_control() && !crate::untrusted::hides_text(*c))
        .take(AFTER_KEEP_TITLE)
        .collect();
    let mut chars = line.chars();
    let first = chars.next()?.to_uppercase();
    Some(format!("{first}{}", chars.as_str()))
}

/// Whether the project's More settings publish what a Keep took in:
/// `Some(true)` for a pull request, `Some(false)` for a push.
fn after_keep_publish(core: &Core, entry: &Entry) -> Option<bool> {
    use crate::protocol::team::AfterKeep;
    let settings = core.project_store().agent_settings().ok()?;
    match settings.more.get(&entry.project)?.after_keep {
        AfterKeep::Push => Some(false),
        AfterKeep::PullRequest => Some(true),
        AfterKeep::Nothing | AfterKeep::Commit => None,
    }
}

/// What the person chose in `review.approve`.
struct Approval {
    commit: Option<String>,
    /// The fingerprint of the files they looked at.
    reviewed: Option<String>,
    /// Apply protected files too.
    include_protected: bool,
}

/// Applies a worker's files to the main checkout, except those the direct
/// session touched, which wait, protected files the person did not
/// include, which wait too, and those the person changed since the worker
/// started, which conflict. All are returned for the person.
async fn approve(
    core: &Core,
    id: &ReviewId,
    choice: Approval,
) -> Result<(ReviewItem, Vec<String>, bool)> {
    let Approval {
        commit,
        reviewed,
        include_protected,
    } = choice;
    let entry = find(core, id)?;
    check_open(&entry)?;
    super::after::may_keep(core, &entry.session)?;
    // The commit names the task that wrote it, for the editor's blame.
    let commit = commit.map(|m| super::push::signed(core, &entry.session, &m));
    // A session still at work would change the worktree while the person
    // reads it: its review would go stale under them. What lands is the
    // snapshot below either way.
    if busy(core, &entry.session) {
        return Err(conflict(
            "The agent is still working on these changes. Keep them once it finishes.",
        ));
    }
    if commit.as_deref().is_some_and(|m| m.trim().is_empty()) {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "the commit message is empty",
        ));
    }
    if entry.mode == SessionMode::Direct {
        // Protected files are already on disk: they are kept only as the
        // person saw them, and only by their choice. Each check reads the
        // same look of the folder as what it keeps.
        let git = git_seen(core, &entry).await;
        let guard = Guard {
            include_protected,
            reviewed,
            hooks_in_tree: git.hooks_in_tree.clone(),
            base: entry.workspace.base.clone(),
        };
        let direct = &core.sessions().direct;
        if commit.is_none() && direct.files(&entry.session).await.is_err() {
            // Ovra no longer knows which files are the agent's (it
            // restarted since): keeping the changes needs no such knowledge.
            let (mut decided, _, tree) = listed(core, &entry, None).await?;
            let ws = &entry.workspace;
            guard
                .admit(core.worktrees(), &ws.dir, &mut decided, tree.as_ref())
                .await?;
            let diffs = freeze(core, &entry, &decided, None).await;
            let entry = update(core, id, |e| {
                e.state = ReviewState::Approved;
                e.decided_git = Some(git);
                e.decided = decided;
                e.decided_diffs = diffs;
            })?;
            return Ok((item(core, &entry).await?, Vec::new(), false));
        }
        let undoable = commit.is_none();
        let outcome = direct.approve(&entry.session, commit, &guard).await?;
        let diffs = freeze(core, &entry, &outcome.files, outcome.seen.as_ref()).await;
        let head = match undoable {
            true => head(core, &entry.project).await,
            false => None,
        };
        let kept = (undoable && direct.can_undo_keep(&entry.session)).then(|| Kept {
            base: entry.workspace.base.clone(),
            copied: None,
            head,
        });
        let entry = update(core, id, |e| {
            e.state = ReviewState::Approved;
            e.kept = kept;
            e.decided_git = Some(git);
            e.decided = outcome.files;
            e.decided_diffs = diffs;
            if let Some(base) = outcome.base {
                e.workspace.base = base;
            }
        })?;
        return Ok((item(core, &entry).await?, outcome.conflicts, false));
    }
    let root = core.root(&entry.project)?;
    // The servers run in the main repository's copy only.
    if main_item(core, &entry) {
        servers_stopped(core, &entry.session).await?;
    }
    let ws = entry.workspace.clone();
    let worktrees = core.worktrees();
    // Only what the person reviewed may land: everything below reads and
    // copies this one snapshot, which must be what the inbox showed them,
    // whatever the worker writes meanwhile.
    let snapshot = worktrees.snapshot(ws.dir.clone()).await?;
    let (mut decided, now, _) = listed(core, &entry, Some(&snapshot)).await?;
    // Read first: the hooks folder in the tree is protected like the rest,
    // here and in the decided record `take` checks.
    let git = git_seen(core, &entry).await;
    mark_hooks(&mut decided, git.hooks_in_tree.as_deref());
    match reviewed {
        None => {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "approving a worker's changes needs the fingerprint of the review you looked at",
            ));
        }
        Some(reviewed) if now.as_ref() != Some(&reviewed) => {
            return Err(conflict(
                "the worker's files changed since you looked at them; review them again",
            ));
        }
        Some(_) => {}
    }
    let mut diffs = freeze(core, &entry, &decided, Some(&snapshot)).await;
    // Protected files land only by the person's explicit choice; until then
    // they wait like files the direct session holds.
    let (waiting, ready): (Vec<FileChange>, Vec<FileChange>) = decided
        .iter()
        .cloned()
        .partition(|f| f.blocked || (f.protected && !include_protected));
    // Without a commit the copy can be taken back: the person's versions
    // from just before it are kept as a snapshot. One the person saves
    // between the copy and the `after` snapshot below counts as the copy's
    // and would be put back too: a window of one git call.
    let before = match commit {
        None => worktrees.snapshot(root.clone()).await.ok(),
        Some(_) => None,
    };
    let mut conflicts = worktrees
        .apply(
            snapshot.clone(),
            ws.base.clone(),
            root.clone(),
            rel_paths(&ready)?,
        )
        .await?;
    // As `behind::merge_for_keep`: only a task's part, and never a
    // protected file the person ticked, lands in a merged version.
    let merged = !include_protected
        && super::behind::merges(core, &entry)
        && merged_in(core, &root, &ws.base, &snapshot, &mut conflicts).await;
    let applied: Vec<RelPath> = rel_paths(&ready)?
        .into_iter()
        .filter(|p| !conflicts.iter().any(|c| c == p.as_str()))
        .collect();
    let written: Vec<String> = applied.iter().map(|p| p.as_str().to_owned()).collect();
    saved_by_person(core, &entry.project, &written);
    let kept = match before {
        Some(before) => match worktrees.snapshot(root.clone()).await {
            Ok(after) => Some(Kept {
                base: ws.base.clone(),
                copied: Some(Taken {
                    before,
                    after,
                    paths: written.clone(),
                }),
                head: head(core, &entry.project).await,
            }),
            Err(_) => None,
        },
        None => None,
    };
    // A folder task's review does not claim what this Keep wrote (JUN-1):
    // the reviewed versions, or, where some were merged with the project's,
    // the checkout as the Keep left it.
    let wrote = match (merged, &kept) {
        (false, _) => Some(snapshot.clone()),
        (
            true,
            Some(Kept {
                copied: Some(taken),
                ..
            }),
        ) => Some(taken.after.clone()),
        (true, _) => worktrees.snapshot(root.clone()).await.ok(),
    };
    if let Some(wrote) = wrote {
        core.sessions()
            .direct
            .kept_elsewhere(&entry.project, &wrote, &written)
            .await;
    }
    if let Some(message) = commit
        && !applied.is_empty()
    {
        let made = worktrees.commit(root, applied, message).await?;
        // The push the agent asked for sends this commit and no other.
        if entry.wants.as_ref().is_some_and(|w| w.push) {
            update(core, id, |e| {
                if let Some(w) = e.wants.as_mut() {
                    w.committed = Some(made.clone());
                }
            })?;
        }
    }
    // Both paths of a waiting rename: a later take then moves the file too.
    conflicts.extend(
        waiting
            .into_iter()
            .flat_map(|f| std::iter::once(f.path).chain(f.from)),
    );
    conflicts.sort();
    conflicts.dedup();
    // What was not copied lives on only in the worktree, so its diff is
    // kept whatever its size: it is the person's way to the worker's version.
    // A rename's diff is under its new path.
    let missing: Vec<RelPath> = conflicts
        .iter()
        .filter(|p| !diffs.contains_key(*p) && decided.iter().any(|f| &f.path == *p))
        .filter_map(|p| RelPath::parse(p).ok())
        .collect();
    if !missing.is_empty()
        && let Ok(patches) = worktrees
            .patches(ws.dir.clone(), ws.base.clone(), snapshot.clone(), missing)
            .await
    {
        diffs.extend(patches);
    }
    // What the worker does from now on is a new review; files left for the
    // person are in the outcome and the decided record. `take` copies them
    // from this snapshot: the version the person approved.
    let base = snapshot;
    let from = ws.base.clone();
    let entry = update(core, id, |e| {
        e.decided_git = Some(git);
        e.kept = kept;
        e.kept_from = Some(from);
        // Approved only if everything the person read is now theirs.
        e.state = if conflicts.is_empty() {
            ReviewState::Approved
        } else {
            ReviewState::PartlyApproved
        };
        e.not_copied.clone_from(&conflicts);
        e.workspace.base = base;
        e.decided = decided;
        e.decided_diffs = diffs;
    })?;
    Ok((item(core, &entry).await?, conflicts, merged))
}

/// Of `conflicts`, the files the project changed since the worker's copy
/// was made that git merges cleanly with the worker's version (the worker
/// built on the version kept before, or changed other lines) get the
/// merged text and leave `conflicts`. They are written by `apply`, with
/// its checks: a path it refuses (a link out of the project, a submodule,
/// a name that is not plain) or one the person saved meanwhile stays.
/// Those both changed in the same place stay for the person. Whether any
/// file was merged in.
async fn merged_in(
    core: &Core,
    root: &std::path::Path,
    base: &str,
    snapshot: &str,
    conflicts: &mut Vec<String>,
) -> bool {
    if conflicts.is_empty() {
        return false;
    }
    let worktrees = core.worktrees();
    let Ok(main) = worktrees.snapshot(root.to_path_buf()).await else {
        return false;
    };
    // Only files the project itself changed since the copy was made; a
    // path `apply` left out for any other reason stays out.
    let Ok(moved) = worktrees
        .diff(root.to_path_buf(), base.to_owned(), main.clone())
        .await
    else {
        return false;
    };
    let Ok(merged) = worktrees
        .merge(
            root.to_path_buf(),
            base.to_owned(),
            snapshot.to_owned(),
            main.clone(),
        )
        .await
    else {
        return false;
    };
    let clean: Vec<RelPath> = conflicts
        .iter()
        .filter(|p| moved.iter().any(|d| &d.path == *p && d.from.is_none()))
        .filter(|p| !merged.conflicts.contains(p) && !merged.whole.contains(p))
        .filter_map(|p| RelPath::parse(p).ok())
        .collect();
    if clean.is_empty() {
        return false;
    }
    let Ok(refused) = worktrees
        .apply(merged.commit, main, root.to_path_buf(), clean.clone())
        .await
    else {
        return false;
    };
    let before = conflicts.len();
    conflicts.retain(|c| !clean.iter().any(|p| p.as_str() == c) || refused.contains(c));
    conflicts.len() < before
}

/// Whether `session` is at work: neither idle nor ended.
/// Ends the servers of a worker's worktree before its files are copied:
/// they run commands that write it.
pub(super) async fn servers_stopped(core: &Core, session: &SessionId) -> Result<()> {
    if crate::servers::worktree_stopped(core, session).await {
        return Ok(());
    }
    Err(conflict(
        "the worker's servers did not stop; try again once they have",
    ))
}

pub(super) fn busy(core: &Core, session: &SessionId) -> bool {
    core.sessions()
        .find(session, |s| {
            // A long run outlives the process, and may still write.
            (!s.status().is_ended() && s.busy()) || s.has_long_runs()
        })
        .unwrap_or(false)
}

/// `review.take`: the worker's version over the person's, for what a partly
/// approved item left. Only what the person approved is copied: a file the
/// worker changed since, or that the direct agent has changed and nobody
/// decided yet, is skipped, and so is a protected file unless
/// `include_protected`: the person chose it, not the approve.
async fn take(
    core: &Core,
    id: &ReviewId,
    include_protected: bool,
) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let _claim = Claim::take(core, &find(core, id)?.project).await;
    let entry = find(core, id)?;
    if entry.state != ReviewState::PartlyApproved {
        return Err(conflict(
            "only a partly approved review has files to copy over yours",
        ));
    }
    if entry.taken.is_some() {
        return Err(conflict("keep or undo the last replace first"));
    }
    if busy(core, &entry.session) {
        return Err(conflict(
            "The agent is working again. Try once it finishes.",
        ));
    }
    let waits = direct_touched(core, &entry.project).await;
    let (_waiting, wanted): (Vec<String>, Vec<String>) = entry
        .not_copied
        .iter()
        .cloned()
        .partition(|p| waits.contains(p));
    // A protected file left by the approve may never have been looked at
    // (it waited for the direct agent then): only the person's explicit
    // choice copies it.
    let (guarded, wanted): (Vec<String>, Vec<String>) = wanted
        .into_iter()
        .partition(|p| !include_protected && guarded(&entry.decided, p));
    if wanted.is_empty() {
        return Err(if guarded.is_empty() {
            conflict("the files left wait for the direct agent; decide its review first")
        } else {
            ProtocolError::new(
                ErrorCode::BadRequest,
                format!(
                    "the files left are protected ({}); look at their diffs and replace with include_protected",
                    guarded.join(", ")
                ),
            )
        });
    }
    // The servers run in the main repository's copy only.
    if main_item(core, &entry) {
        servers_stopped(core, &entry.session).await?;
    }
    let ws = entry.workspace.clone();
    let worktrees = core.worktrees();
    // Since the approve the base is the worktree as the person approved it.
    let since: BTreeSet<String> = worktrees
        .changes(ws.dir.clone(), ws.base.clone())
        .await?
        .into_iter()
        .flat_map(|d| std::iter::once(d.path).chain(d.from))
        .collect();
    let (changed, same): (Vec<String>, Vec<String>) =
        wanted.into_iter().partition(|p| since.contains(p));
    // Files that wait stay listed as not copied; they are not "skipped".
    let mut skipped = changed;
    let mut written = Vec::new();
    let mut taken = None;
    if !same.is_empty() {
        let root = core.root(&entry.project)?;
        let paths = same
            .iter()
            .map(|p| RelPath::parse(p))
            .collect::<Result<Vec<_>>>()?;
        // The base is the snapshot the person approved: its version, not
        // whatever is on the worker's disk now.
        let done = worktrees.take(ws.base.clone(), root.clone(), paths).await?;
        written = same
            .into_iter()
            .filter(|p| !done.skipped.contains(p))
            .collect();
        skipped.extend(done.skipped);
        saved_by_person(core, &entry.project, &written);
        // A folder task's review does not claim what this wrote (JUN-1).
        core.sessions()
            .direct
            .kept_elsewhere(&entry.project, &ws.base, &written)
            .await;
        if !written.is_empty() {
            // `after` is what the take wrote, so an undo leaves alone what
            // the person changed after it.
            taken = Some(Taken {
                before: done.undo,
                after: done.after,
                paths: written.clone(),
            });
        }
    }
    skipped.sort();
    let entry = update(core, id, |e| {
        e.not_copied.retain(|p| !written.contains(p));
        if e.not_copied.is_empty() {
            e.state = ReviewState::Approved;
        }
        e.taken = taken;
    })?;
    Ok((item(core, &entry).await?, skipped, written))
}

/// Tells direct mode at once, before anything awaits, that a Keep wrote
/// `paths`: a direct tool's result handled meanwhile then never makes them
/// the agent's alone.
fn saved_by_person(core: &Core, project: &ProjectId, paths: &[String]) {
    for path in paths {
        core.sessions().direct.person_saved(project, path);
    }
}

/// Whether `path`, left by an approve, is protected: one of the `decided`
/// files with it as its path or old path was marked so, or the path itself is.
fn guarded(decided: &[FileChange], path: &str) -> bool {
    protected::changes(path, None)
        || decided
            .iter()
            .any(|f| f.protected && (f.path == path || f.from.as_deref() == Some(path)))
}

/// `review.undo_take`: the person's versions from just before the last take.
/// A file changed since the take stays as it is and is listed as a conflict.
async fn undo_take(core: &Core, id: &ReviewId) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let _claim = Claim::take(core, &find(core, id)?.project).await;
    let entry = find(core, id)?;
    let Some(taken) = entry.taken.clone() else {
        return Err(conflict("there is no replace to undo"));
    };
    let root = core.root(&entry.project)?;
    let worktrees = core.worktrees();
    let since: BTreeSet<String> = worktrees
        .changes(root.clone(), taken.after.clone())
        .await?
        .into_iter()
        .map(|d| d.path)
        .collect();
    let (conflicts, back): (Vec<String>, Vec<String>) =
        taken.paths.into_iter().partition(|p| since.contains(p));
    if !back.is_empty() {
        let rel = back
            .iter()
            .map(|p| RelPath::parse(p))
            .collect::<Result<Vec<_>>>()?;
        worktrees.restore(root, taken.before, rel).await?;
    }
    let entry = update(core, id, |e| {
        for p in &back {
            if !e.not_copied.contains(p) {
                e.not_copied.push(p.clone());
            }
        }
        e.not_copied.sort();
        if !e.not_copied.is_empty() {
            e.state = ReviewState::PartlyApproved;
        }
        e.taken = None;
    })?;
    Ok((item(core, &entry).await?, conflicts, back))
}

/// `review.undo_keep`: the item is open again with the changes it had when
/// it was kept. A worker's copy into the project is taken back: each file
/// it wrote goes back to the person's version, unless it changed since.
/// Once the worker's folder was removed (its task ended) nothing is left
/// to review again: the copy is still taken back, and the item counts as
/// discarded.
async fn undo_keep(core: &Core, id: &ReviewId) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let _claim = Claim::take(core, &find(core, id)?.project).await;
    end_committed_keeps(core, &find(core, id)?.project).await;
    let entry = find(core, id)?;
    let Some(kept) = entry.kept.clone() else {
        return Err(conflict("there is no keep to undo"));
    };
    if entry.taken.is_some() {
        return Err(conflict("undo the replace first"));
    }
    if entry.pull_request.is_some() {
        return Err(conflict(
            "the kept changes went out as a pull request; close it on GitHub instead",
        ));
    }
    if busy(core, &entry.session) {
        return Err(conflict(
            "The agent is working again. Undo the keep once it finishes.",
        ));
    }
    let mut conflicts = Vec::new();
    let mut back = Vec::new();
    let gone = entry.mode != SessionMode::Direct && super::tasks::cleaned(core, &entry.session);
    let base = if entry.mode == SessionMode::Direct {
        core.sessions().direct.undo_keep(&entry.session).await?
    } else {
        let ws = &entry.workspace;
        let worktrees = core.worktrees();
        // Since the keep, the base is the worker's folder as it was kept.
        if !gone && worker_changed(core, ws).await? {
            return Err(conflict(
                "the worker changed files since you kept its changes; review those first",
            ));
        }
        if let Some(copied) = kept.copied {
            let root = core.root(&entry.project)?;
            let since: BTreeSet<String> = worktrees
                .changes(root.clone(), copied.after.clone())
                .await?
                .into_iter()
                .flat_map(|d| std::iter::once(d.path).chain(d.from))
                .collect();
            (conflicts, back) = copied.paths.into_iter().partition(|p| since.contains(p));
            if !back.is_empty() {
                let rel = back
                    .iter()
                    .map(|p| RelPath::parse(p))
                    .collect::<Result<Vec<_>>>()?;
                worktrees.restore(root, copied.before, rel).await?;
            }
        }
        kept.base
    };
    let entry = update(core, id, |e| {
        e.kept = None;
        e.not_copied = Vec::new();
        if gone {
            // The record of what was decided stays, now as discarded.
            e.state = ReviewState::Rejected;
            return;
        }
        e.state = ReviewState::Open;
        // Undone, it waits for the person's own decision (`auto_keep`).
        e.manual = true;
        e.ready_tick = super::settle::tick();
        e.kept_from = None;
        e.workspace.base = base;
        e.decided = Vec::new();
        e.decided_diffs = BTreeMap::new();
        e.decided_git = None;
    })?;
    Ok((item(core, &entry).await?, conflicts, back))
}

/// How a pull request sees an item: an open one as it is; a worker's kept
/// one as it was just before the keep (open, from the same base), while its
/// worktree still holds what was kept and nothing since. Answers whether it
/// was kept. Anything else is refused.
pub(super) async fn kept_view(core: &Core, entry: Entry) -> Result<(Entry, bool)> {
    if entry.state == ReviewState::Open {
        return Ok((entry, false));
    }
    // Only a full keep: a partly kept item's worker holds files the
    // person did not take.
    let kept = entry.state == ReviewState::Approved;
    let (true, Some(from)) = (kept, entry.kept_from.clone()) else {
        return Err(conflict(
            "only an open or kept review can become a pull request",
        ));
    };
    if entry.pull_request.is_some() {
        return Err(conflict("this item has a pull request already"));
    }
    if super::tasks::cleaned(core, &entry.session) {
        return Err(conflict(
            "the worker's folder was removed, so its kept changes cannot be pushed from it",
        ));
    }
    let ws = &entry.workspace;
    if !core
        .worktrees()
        .changes(ws.dir.clone(), ws.base.clone())
        .await?
        .is_empty()
    {
        return Err(conflict(
            "the worker changed files since you kept its changes; review those first",
        ));
    }
    let mut view = entry;
    view.state = ReviewState::Open;
    view.workspace.base = from;
    Ok((view, true))
}

/// A kept item that went out as a pull request: its checks are polled.
pub(super) fn published_kept(entry: &Entry) -> bool {
    entry.state == ReviewState::Approved
        && entry.kept_from.is_some()
        && entry.pull_request.is_some()
}

/// The project's HEAD commit, if git can say.
async fn head(core: &Core, project: &ProjectId) -> Option<String> {
    let root = core.root(project).ok()?;
    core.git_service().status(root).await.ok()??.head
}

/// Ends the undo of each keep of `project` whose files a commit took in
/// since: undoing it would leave the person an uncommitted change against
/// their own commit. Another decision does not end it: an undo only puts
/// back files nothing changed since. When HEAD moved and the commits
/// cannot be compared, the undo ends too.
pub(crate) async fn end_committed_keeps(core: &Core, project: &ProjectId) {
    let kept: Vec<Entry> = core
        .orchestration_state()
        .lock()
        .reviews
        .iter()
        .filter(|r| &r.project == project && r.kept.as_ref().is_some_and(|k| k.head.is_some()))
        .cloned()
        .collect();
    if kept.is_empty() {
        return;
    }
    let (Ok(root), Some(now)) = (core.root(project), head(core, project).await) else {
        return;
    };
    for entry in kept {
        let Some(was) = entry.kept.as_ref().and_then(|k| k.head.clone()) else {
            continue;
        };
        if was == now {
            continue;
        }
        let mine = kept_paths(&entry);
        let committed = match core.worktrees().diff(root.clone(), was, now.clone()).await {
            Ok(deltas) => deltas
                .iter()
                .flat_map(|d| std::iter::once(&d.path).chain(d.from.as_ref()))
                .any(|p| mine.contains(p)),
            Err(_) => true,
        };
        if committed {
            end_keep(core, &entry).await;
        }
    }
}

/// The files `entry`'s keep wrote, or kept on disk for a direct session.
fn kept_paths(entry: &Entry) -> BTreeSet<String> {
    match entry.kept.as_ref().and_then(|k| k.copied.as_ref()) {
        Some(copied) => copied.paths.iter().cloned().collect(),
        None => entry
            .decided
            .iter()
            .flat_map(|f| std::iter::once(f.path.clone()).chain(f.from.clone()))
            .collect(),
    }
}

/// Ends `entry`'s keep undo and says so.
async fn end_keep(core: &Core, entry: &Entry) {
    let ended = {
        let orchestration = core.orchestration_state();
        let mut state = orchestration.lock();
        let found = state
            .reviews
            .iter_mut()
            .find(|r| r.id == entry.id)
            .and_then(|r| r.kept.take());
        if found.is_some() {
            orchestration.save(&state);
        }
        found.is_some()
    };
    if ended {
        end_keep_undo(core, entry).await;
        core.emit(ReviewEvent::Changed {
            project: entry.project.clone(),
            id: entry.id.clone(),
        });
    }
}

/// Lets direct mode forget the keep `entry` no longer offers to undo.
async fn end_keep_undo(core: &Core, entry: &Entry) {
    if entry.mode == SessionMode::Direct {
        core.sessions().direct.end_keep_undo(&entry.session).await;
    }
}

/// Discards item `id`'s changes, records it and tells the task's
/// coordinator: the person's `review.reject`, or the coordinator's on the
/// person's own `words` (`super::settle`).
pub(super) async fn discard(
    core: &Core,
    id: &ReviewId,
    words: Option<String>,
) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let entry = find(core, id)?;
    if main_item(core, &entry) {
        super::check::forget(core, &entry.session);
    }
    let outcome = reject(core, id).await?;
    // Its Keep no longer waits to be pushed.
    if let Some(task) = super::tasks::of_worker(core, &entry.session) {
        super::land::offline::done(core, &task.id, id);
    }
    let what = match &words {
        Some(words) if words == LEAD_ALONE => {
            audit(core, &outcome.0, ReviewAction::CoordinatorDiscarded);
            "had its work discarded by you, as the task's level lets you decide"
        }
        Some(words) => {
            on_words(core, &outcome.0, ReviewAction::CoordinatorDiscarded, words).await;
            "had its work discarded by you on the person's words"
        }
        None => {
            audit(core, &outcome.0, ReviewAction::Rejected);
            "had its work rejected by the person; its changes were discarded"
        }
    };
    super::after::decided(core, &outcome.0.session);
    prune(core, &outcome.0.project).await;
    clean_up(core, outcome.0.project.clone(), outcome.0.session.clone()).await;
    super::tasks::tell_coordinator(core, &outcome.0.session, what);
    Ok(outcome)
}

/// The `words` of a keep or discard the task's lead decided on its own,
/// at Auto and above (`super::settle`): recorded as the lead's, with none
/// of the person's words.
pub(super) const LEAD_ALONE: &str = "";

/// What Ovra's own keep records: partly kept when some files stayed out.
fn action_if_whole(partly: bool) -> ReviewAction {
    if partly {
        ReviewAction::PartlyApproved
    } else {
        ReviewAction::AutoKept
    }
}

/// The `words` of a keep Ovra made because every change of the item was
/// already in the project (`super::landed`): nobody decided anything.
pub(super) const IN_PROJECT: &str = "\u{0}in the project";

/// Records that the task's coordinator decided `item` on the person's
/// `words`, kept with the entry as they are redacted.
async fn on_words(core: &Core, item: &ReviewItem, action: ReviewAction, words: &str) {
    let (project, session) = (item.project.clone(), item.session.clone());
    crate::audit::agent_text(
        core.clone(),
        project,
        Some(session),
        words.to_owned(),
        |text| decision(item, action, Some(text)),
    )
    .await;
}

/// Puts a worker's worktree back to where it started, keeping the diff for
/// a later comment. Nothing in the main checkout changes.
async fn reject(core: &Core, id: &ReviewId) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let entry = find(core, id)?;
    check_open(&entry)?;
    if entry.mode == SessionMode::Direct {
        return reject_direct(core, &entry).await;
    }
    let ws = entry.workspace.clone();
    let worktrees = core.worktrees();
    let files = files(core, &entry).await?;
    let diffs = freeze(core, &entry, &files, None).await;
    let diff = worktrees
        .patch(ws.dir.clone(), ws.base.clone(), rel_paths(&files)?)
        .await?;
    // What Undo brings back: without it, Discard could not act at once.
    let tree = worktrees.snapshot(ws.dir.clone()).await?;
    worktrees
        .restore(ws.dir, ws.base, rel_paths(&files)?)
        .await?;
    let restored = files.iter().map(|f| f.path.clone()).collect();
    let git = git_seen(core, &entry).await;
    let entry = update(core, id, |e| {
        e.state = ReviewState::Rejected;
        e.decided_git = Some(git);
        e.rejected = Some(diff);
        e.decided = files;
        e.decided_diffs = diffs;
        e.unreject = Some(Unreject {
            tree,
            at_ms: agents::now_ms(),
        });
    })?;
    if main_item(core, &entry) {
        super::overlap::discarded(core, &entry.session);
    }
    Ok((item(core, &entry).await?, Vec::new(), restored))
}

/// Restores a direct session's own files from its baseline (ADR 0005);
/// files someone else changed too stay and come back as conflicts.
async fn reject_direct(
    core: &Core,
    entry: &Entry,
) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let outcome = core.sessions().direct.reject(&entry.session).await?;
    // From the snapshot taken just before the revert.
    let diffs = freeze(core, entry, &outcome.files, outcome.seen.as_ref()).await;
    let git = git_seen(core, entry).await;
    let entry = update(core, &entry.id, |e| {
        e.state = ReviewState::Rejected;
        e.decided_git = Some(git);
        e.decided = outcome.files;
        e.decided_diffs = diffs;
        e.rejected = Some(outcome.diff);
        if let Some(base) = outcome.base {
            e.workspace.base = base;
        }
    })?;
    Ok((
        item(core, &entry).await?,
        outcome.conflicts,
        outcome.restored,
    ))
}

/// Puts back what a direct session's last reject reverted; the item is open
/// again, as before the reject.
async fn undo_reject(core: &Core, id: &ReviewId) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let entry = find(core, id)?;
    if entry.mode != SessionMode::Direct {
        return undo_reject_worker(core, &entry).await;
    }
    if entry.state != ReviewState::Rejected {
        return Err(conflict("only a rejected direct session can be undone"));
    }
    let outcome = core.sessions().direct.undo_reject(&entry.session).await?;
    let entry = update(core, id, |e| {
        e.state = ReviewState::Open;
        // Undone, it waits for the person's own decision (`auto_keep`).
        e.manual = true;
        e.ready_tick = super::settle::tick();
        e.decided_git = None;
        e.rejected = None;
        e.decided = Vec::new();
        e.decided_diffs = BTreeMap::new();
        if let Some(base) = outcome.base {
            e.workspace.base = base;
        }
    })?;
    Ok((
        item(core, &entry).await?,
        outcome.conflicts,
        outcome.restored,
    ))
}

/// Whether a worker's copy differs from its base, beyond the sandbox's
/// placeholders that come and go with its process.
async fn worker_changed(core: &Core, ws: &Workspace) -> Result<bool> {
    let changes = core
        .worktrees()
        .changes(ws.dir.clone(), ws.base.clone())
        .await?;
    Ok(changes.iter().any(|d| !protected::is_placeholder(d)))
}

/// Writes a worker's discarded files back into its copy, from the
/// snapshot taken just before Discard, within [`UNDO_DISCARD_MS`] and while
/// the copy is there; the item is open again and waits for the person.
async fn undo_reject_worker(
    core: &Core,
    entry: &Entry,
) -> Result<(ReviewItem, Vec<String>, Vec<String>)> {
    let Some(unreject) = entry.unreject.clone().filter(|_| undoable_reject(entry)) else {
        return Err(conflict("this discard can no longer be undone"));
    };
    if super::tasks::cleaned(core, &entry.session) {
        return Err(conflict(
            "this discard can no longer be undone: its copy is gone",
        ));
    }
    let ws = entry.workspace.clone();
    let worktrees = core.worktrees();
    // Discard put the copy back on its base: anything there now is the
    // worker's new work, which the snapshot would write over.
    if worker_changed(core, &ws).await? {
        return Err(conflict(
            "the worker changed files since you discarded its changes; review those first",
        ));
    }
    let paths: Vec<String> = entry.decided.iter().map(|f| f.path.clone()).collect();
    let conflicts = worktrees
        .apply(unreject.tree, ws.base, ws.dir, rel_paths(&entry.decided)?)
        .await?;
    let entry = update(core, &entry.id, |e| {
        e.state = ReviewState::Open;
        // Undone, it waits for the person's own decision (`auto_keep`).
        e.manual = true;
        e.ready_tick = super::settle::tick();
        e.decided_git = None;
        e.rejected = None;
        e.decided = Vec::new();
        e.decided_diffs = BTreeMap::new();
        e.unreject = None;
    })?;
    super::tasks::tell_coordinator(
        core,
        &entry.session,
        "had the discard of its work undone by the person; its changes wait for review again",
    );
    let restored = paths
        .into_iter()
        .filter(|p| !conflicts.contains(p))
        .collect();
    Ok((item(core, &entry).await?, conflicts, restored))
}

/// The text of each line the person commented on, as the item showed it,
/// for Ovra's note under their comments: line numbers go stale as soon as
/// the agent changes the file above one, which it does while it works
/// through the first comments of a batch. Lines that cannot be read now
/// are left out; `None` when none can.
async fn commented_lines(core: &Core, id: &ReviewId, lines: &[LineComment]) -> Option<String> {
    if lines.is_empty() {
        return None;
    }
    let entry = find(core, id).ok()?;
    let ws = entry.workspace.clone();
    let worktrees = core.worktrees();
    let now = match current(core, &entry).await {
        Ok((_, Some(tree))) => Some(tree),
        _ => worktrees.look(ws.dir.clone()).await.ok(),
    };
    let mut files = BTreeMap::new();
    let mut quoted = Vec::new();
    for c in lines {
        let tree = if c.old {
            Some(ws.base.clone())
        } else {
            now.clone()
        };
        let Some(tree) = tree else { continue };
        let key = (c.path.clone(), c.old);
        if !files.contains_key(&key) {
            let read = match RelPath::parse(&c.path) {
                Ok(path) => worktrees
                    .read(ws.dir.clone(), tree, path, MAX_FILE_BYTES)
                    .await
                    .ok()
                    .flatten()
                    .and_then(|f| f.bytes)
                    .and_then(|b| String::from_utf8(b).ok()),
                Err(_) => None,
            };
            files.insert(key.clone(), read);
        }
        let line = files
            .get(&key)
            .and_then(Option::as_ref)
            .and_then(|text| text.lines().nth(c.line.saturating_sub(1) as usize));
        if let Some(line) = line {
            quoted.push((c.path.clone(), c.line, c.old, line.to_owned()));
        }
    }
    super::hunks::lines_note(&quoted)
}

/// Reopens the item and sends `text` to its session, resuming it if it
/// ended. After a reject, the agent also gets the diff it lost; with line
/// comments, Ovra's note of the lines they are on (`quoted`).
async fn comment(core: &Core, id: &ReviewId, text: String, quoted: Option<String>) -> Result<()> {
    agents::check_text(&text)?;
    let entry = find(core, id)?;
    // The person's words and Ovra's note of what was rejected go as one
    // message, each part shown with its author.
    let mut message = vec![(text.clone(), MessageFrom::Person)];
    message.extend(quoted.map(|q| (q, MessageFrom::Ovra)));
    if !entry.discards.is_empty() {
        let note = super::hunks::discards_note(&entry.discards);
        message.push((note, MessageFrom::Ovra));
    }
    if !entry.updates.is_empty() {
        message.push((entry.updates.note(), MessageFrom::Ovra));
    }
    if let Some(diff) = entry
        .rejected
        .as_ref()
        .filter(|_| entry.state == ReviewState::Rejected)
    {
        let used = message.iter().map(|(t, _)| t.len()).sum();
        let note = rejected_note(used, diff);
        message.push((note, MessageFrom::Ovra));
    }
    // A decided item stays the record of its decision: what the session
    // changes next opens a new item (`follow_up`), so a rejected item never
    // comes back open with nothing in it. A published one opens again, to
    // update its pull request.
    if entry.state == ReviewState::Published {
        update(core, id, |e| e.state = ReviewState::Open)?;
    }
    // The record keeps the person's words and the files they were about,
    // read before the agent goes on and changes more; an item whose files
    // cannot be read now is recorded without them.
    let shown = item(core, &entry).await.ok();
    continue_session(core, &entry.session, message).await?;
    let (project, session) = (entry.project.clone(), entry.session.clone());
    crate::audit::agent_text(
        core.clone(),
        project,
        Some(session),
        text,
        |text| match &shown {
            Some(shown) => decision(shown, ReviewAction::ChangesAsked, Some(text)),
            None => AuditEvent::ReviewDecided {
                review: entry.id.clone(),
                action: ReviewAction::ChangesAsked,
                files: Vec::new(),
                more_files: 0,
                note: Some(text),
            },
        },
    )
    .await;
    if !entry.discards.is_empty() || !entry.updates.is_empty() {
        update(core, id, |e| {
            // Only what the note named: a discard made meanwhile is told
            // with the next message.
            e.discards.retain(|p| !entry.discards.contains(p));
            e.updates = super::behind::Updates::default();
        })?;
    }
    Ok(())
}

/// Sends `text` as the session's next message, resuming it if it ended.
pub(super) async fn continue_session(
    core: &Core,
    session: &SessionId,
    parts: agents::Parts,
) -> Result<()> {
    let ended = core.sessions().find(session, |s| s.status().is_ended())?;
    let ctx = core.agents_ctx();
    if ended {
        agents::resume(&ctx, session.clone(), parts).await?;
    } else {
        agents::send(&ctx, session.clone(), parts)?;
    }
    Ok(())
}

/// Ovra's note of a rejected `diff`, to follow a comment of `comment_len`
/// bytes in one message, which has a size limit.
fn rejected_note(comment_len: usize, diff: &str) -> String {
    let room = agents::MAX_TEXT_BYTES.saturating_sub(comment_len + WRAPPER_BYTES);
    // The diff is the agent's own text, so it goes inside `untrusted`,
    // whose escaping makes `&`, `<` and `>` longer.
    let cost = |c: char| match c {
        '&' => 5,
        '<' | '>' => 4,
        c => c.len_utf8(),
    };
    let cut = super::fair_diff::cut(diff, room, cost);
    format!(
        "Ovra: the person rejected your changes, and they were reverted. This was the rejected diff:\n{}",
        crate::untrusted::untrusted("rejected diff", &cut)
    )
}

/// `request_review`: the agent's summary, shown in the inbox.
/// What the agent asked a Keep to do with git (`docs/specs/task-git.md`):
/// commit with `commit`, then push the folder's branch when `push`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(super) struct Wants {
    pub(super) commit: String,
    pub(super) push: bool,
    /// The commit the Keep made with it: the push sends only that.
    #[serde(default)]
    pub(super) committed: Option<String>,
}

pub(super) fn request(
    core: &Core,
    session: &SessionId,
    summary: String,
    wants: Option<Wants>,
) -> Result<Entry> {
    let mut entry = of_session(core, session)
        .ok_or_else(|| conflict("this session has no changes to review"))?;
    no_merge_waits(&entry)?;
    if entry.state == ReviewState::Published {
        entry.state = ReviewState::Open;
    } else if entry.state != ReviewState::Open {
        entry = open_after(core, &entry);
    }
    let state = entry.state;
    let entry = update(core, &entry.id, |e| {
        e.summary = Some(summary.clone());
        e.requested = true;
        e.requested_tree = None;
        e.requests += 1;
        e.state = state;
        e.wants = wants.clone();
        ready_now(e);
    })?;
    // Its open items in linked repositories carry the same summary.
    for repo in super::repos::task_repos(core, session).iter().skip(1) {
        if let Some(linked) = of_session_in(core, session, repo).filter(|e| live(e.state)) {
            let _ = update(core, &linked.id, |e| {
                e.summary = Some(summary.clone());
                ready_now(e);
            });
        }
    }
    core.emit(ReviewEvent::Requested {
        project: entry.project.clone(),
        id: entry.id.clone(),
    });
    Ok(entry)
}

/// Opens a new item for what each session of `project` changed since its
/// latest item was decided, so new work is not hidden in a decided item.
/// Changes made only outside the agent open nothing; a reject that can
/// still be undone keeps its item.
async fn follow_up(core: &Core, project: &ProjectId) {
    let latest: Vec<Entry> = {
        let state = core.orchestration_state().lock();
        let mut seen = BTreeSet::new();
        state
            .reviews
            .iter()
            .rev()
            .filter(|r| &r.project == project && seen.insert(r.session.clone()))
            .filter(|r| !live(r.state))
            .cloned()
            .collect()
    };
    for entry in latest {
        let undoable = entry.state == ReviewState::Rejected
            && entry.mode == SessionMode::Direct
            && core.sessions().direct.can_undo(&entry.session);
        if undoable || super::tasks::cleaned(core, &entry.session) {
            continue;
        }
        let new = files(core, &entry).await.unwrap_or_default();
        if new.iter().any(|f| f.by != ChangedBy::Outside) {
            let opened = open_after(core, &entry);
            core.emit(ReviewEvent::Changed {
                project: opened.project.clone(),
                id: opened.id,
            });
        }
    }
}

/// A new open item for `decided`'s session, comparing from where the
/// decision left it.
fn open_after(core: &Core, decided: &Entry) -> Entry {
    let orchestration = core.orchestration_state();
    let mut state = orchestration.lock();
    state.reviews_made += 1;
    let entry = Entry {
        id: ReviewId(format!("r{}", state.reviews_made)),
        state: ReviewState::Open,
        summary: None,
        requested: false,
        requested_tree: None,
        requests: 0,
        rejected: None,
        not_copied: Vec::new(),
        taken: None,
        decided: Vec::new(),
        decided_diffs: BTreeMap::new(),
        decided_git: None,
        pull_request: None,
        published_from: None,
        pending_push: None,
        agent_pushed: None,
        merging: None,
        wants: None,
        discarded: None,
        check: None,
        updates: super::behind::Updates::default(),
        kept: None,
        kept_from: None,
        ready_ms: Some(agents::now_ms()),
        ready_tick: super::settle::tick(),
        auto_kept: false,
        in_project: false,
        // What follows a discard, or an item the person took in hand,
        // is new work they asked for: it waits for them too.
        manual: decided.manual || decided.state == ReviewState::Rejected,
        asked_to_check: false,
        held: None,
        combining: Vec::new(),
        unreject: None,
        // Its copy goes back no further than the decision.
        turns: super::copy_turns::Turns::after_decision(),
        // What the person called fine stays fine for the task's next work.
        keys_said: String::new(),
        ..decided.clone()
    };
    // New work ends the undo of the decided item's last replace, of its
    // keep and of its discard: that would hide the new work in the
    // reopened item.
    let mut ended_undo = false;
    if let Some(old) = state.reviews.iter_mut().find(|r| r.id == decided.id) {
        ended_undo = old.taken.take().is_some();
        ended_undo |= old.kept.take().is_some();
        ended_undo |= old.kept_from.take().is_some();
        ended_undo |= old.unreject.take().is_some();
    }
    state.reviews.push(entry.clone());
    orchestration.save(&state);
    drop(state);
    if ended_undo {
        core.emit(ReviewEvent::Changed {
            project: decided.project.clone(),
            id: decided.id.clone(),
        });
    }
    entry
}

/// The diffs of `files` as they are in `at` (a snapshot of the workspace)
/// or else now, to keep with the decision; none for a change too big to
/// keep (its file list is kept either way).
async fn freeze(
    core: &Core,
    entry: &Entry,
    files: &[FileChange],
    at: Option<&String>,
) -> BTreeMap<String, String> {
    let mut diffs = BTreeMap::new();
    if files.len() > KEPT_DIFF_FILES {
        return diffs;
    }
    let ws = &entry.workspace;
    let paths = files.iter().filter_map(|f| RelPath::parse(&f.path).ok());
    let worktrees = core.worktrees();
    let now = match at {
        Some(at) => Ok(at.clone()),
        None => worktrees.look(ws.dir.clone()).await,
    };
    let patches = match now {
        Ok(now) => {
            let paths = paths.collect();
            worktrees
                .patches(ws.dir.clone(), ws.base.clone(), now, paths)
                .await
        }
        Err(e) => Err(e),
    };
    let Ok(patches) = patches else {
        return diffs;
    };
    let mut bytes = 0;
    for file in files {
        let Some(patch) = patches.get(&file.path) else {
            continue;
        };
        bytes += patch.len();
        if bytes > KEPT_DIFF_BYTES {
            return BTreeMap::new();
        }
        diffs.insert(file.path.clone(), patch.clone());
    }
    diffs
}

/// After a decision: tells the worktrees which snapshots of the project's
/// repository its reviews still compare against, so the others can go.
/// While direct mode still tracks a session of the project (its agent
/// runs, its attribution is still known, or a reject can be undone), it
/// needs snapshots of its own, and nothing is pruned.
async fn prune(core: &Core, project: &ProjectId) {
    let direct = &core.sessions().direct;
    if direct.writer(project).is_some() {
        return;
    }
    let entries: Vec<Entry> = core
        .orchestration_state()
        .lock()
        .reviews
        .iter()
        .filter(|r| &r.project == project)
        .cloned()
        .collect();
    for entry in entries.iter().filter(|e| e.mode == SessionMode::Direct) {
        if direct.can_undo(&entry.session) || direct.files(&entry.session).await.is_ok() {
            return;
        }
    }
    let keep: BTreeSet<String> = entries
        .into_iter()
        .flat_map(|e| {
            let kept = e.kept.and_then(|k| k.copied).map(|t| [t.before, t.after]);
            let taken = e.taken.map(|t| [t.before, t.after]).into_iter().flatten();
            let taken = taken.chain(kept.into_iter().flatten());
            let discarded = e.discarded.map(|d| d.snapshots()).into_iter().flatten();
            // A discard that can still be undone.
            let unreject = e.unreject.filter(Unreject::fresh).map(|u| u.tree);
            // A kept worker's base, while its folder can still be pushed from.
            let from = e
                .kept_from
                .filter(|_| !super::tasks::cleaned(core, &e.session));
            // A live item's last step and turns.
            let turns: Vec<String> = if live(e.state) {
                e.turns.snapshots().collect()
            } else {
                Vec::new()
            };
            let step = e.step.filter(|_| live(e.state));
            std::iter::once(e.workspace.base)
                .chain(step)
                .chain(turns)
                .chain(from)
                .chain(taken)
                .chain(discarded)
                .chain(unreject)
        })
        .collect();
    if let Ok(root) = core.root(project) {
        // Failing to prune only keeps more than needed.
        let _ = core
            .worktrees()
            .prune_snapshots(root, keep.into_iter().collect())
            .await;
    }
}

#[cfg(test)]
mod fingerprint_tests {
    use super::*;

    fn rename() -> Delta {
        Delta {
            path: "new.rs".into(),
            kind: ChangeKind::Renamed,
            from: Some("old.rs".into()),
            additions: 0,
            deletions: 0,
            version: "100644 abc".into(),
        }
    }

    #[test]
    fn the_fingerprint_names_the_base_and_what_waits() {
        let deltas = [rename()];
        let none = BTreeSet::new();
        let plain = fingerprint("base1", &deltas, &none);
        // The same changes over another base are another review.
        assert_ne!(plain, fingerprint("base2", &deltas, &none));
        // A rename waits when either of its paths does.
        let old = BTreeSet::from(["old.rs".to_owned()]);
        let new = BTreeSet::from(["new.rs".to_owned()]);
        assert_ne!(plain, fingerprint("base1", &deltas, &old));
        assert_eq!(
            fingerprint("base1", &deltas, &old),
            fingerprint("base1", &deltas, &new)
        );
    }
}
