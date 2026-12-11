//! A worker's worktree when the project moved on since its base
//! (`docs/specs/main-moved.md`): `ReviewItem::behind` warns before Keep,
//! and `review.update` brings the project's changes in.

use std::collections::BTreeSet;
use std::path::Path;

use super::review::{self, Entry};
use super::{Result, conflict};
use crate::Core;
use crate::path::RelPath;
use crate::protocol::agents::{MessageFrom, SessionMode};
use crate::protocol::review::{Behind, Held, ReviewId, ReviewItem, ReviewState};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::Delta;

/// What the last updates brought into a worker's worktree since the agent
/// last heard from the person: the next comment tells it.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Updates {
    files: BTreeSet<String>,
    conflicts: BTreeSet<String>,
}

impl Updates {
    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Ovra's note to the agent; file names are anyone's words.
    pub(super) fn note(&self) -> String {
        self.note_by("the person")
    }

    /// As [`Self::note`], naming who brought the changes in.
    fn note_by(&self, who: &str) -> String {
        let count = match self.files.len() {
            1 => "1 file".to_owned(),
            n => format!("{n} files"),
        };
        let mut note = format!(
            "Ovra: {who} brought the project's latest changes into your worktree ({count}), so files may differ from what you last read; read them again before you change them."
        );
        if !self.conflicts.is_empty() {
            let list: Vec<&str> = self.conflicts.iter().map(String::as_str).collect();
            note.push_str(&format!(
                " Where your changes and the project's met, these files now hold git conflict markers (<<<<<<<, =======, >>>>>>>):\n{}\n{}",
                crate::untrusted::untrusted("file names", &list.join("\n")),
                super::resolve::RULES
            ));
        }
        note
    }
}

/// Every path a delta names, the old path of a rename too.
fn paths(deltas: &[Delta]) -> BTreeSet<&str> {
    deltas
        .iter()
        .flat_map(|d| std::iter::once(d.path.as_str()).chain(d.from.as_deref()))
        .collect()
}

/// Whether `entry` can be behind: an open worker item whose work lands
/// in the folder. Work that may land on a pull request is built on the
/// remote's base, never on the person's folder (ADR 0045).
fn applies(core: &Core, entry: &Entry) -> bool {
    entry.mode == SessionMode::Isolated
        && entry.state == ReviewState::Open
        && !super::land::may_land(core, entry)
}

/// Fills `item.behind` from `main`, a look of the project's checkout at
/// `root`. Leaves it `None` when that cannot be read.
pub(super) async fn fill(
    core: &Core,
    entry: &Entry,
    item: &mut ReviewItem,
    root: &Path,
    main: &str,
) {
    if !applies(core, entry) {
        return;
    }
    let Ok(moved) = core
        .worktrees()
        .diff(
            root.to_owned(),
            entry.workspace.base.clone(),
            main.to_owned(),
        )
        .await
    else {
        return;
    };
    if moved.is_empty() {
        return;
    }
    let changed = paths(&moved);
    let clashes = item
        .files
        .iter()
        .filter(|f| {
            changed.contains(f.path.as_str())
                || f.from.as_deref().is_some_and(|p| changed.contains(p))
        })
        .map(|f| f.path.clone())
        .collect();
    item.behind = Some(Behind {
        files: u32::try_from(moved.len()).unwrap_or(u32::MAX),
        clashes,
        merges: merges(core, entry),
    });
}

/// Whether `entry`'s Keep merges with the project by itself: a part of a
/// split task (`docs/specs/keep-all-parts.md`) whose work was not pushed
/// (what came in would reach its pull request unseen).
pub(super) fn merges(core: &Core, entry: &Entry) -> bool {
    super::tasks::of_worker(core, &entry.session).is_some_and(|t| !t.solo) && !pushed(entry)
}

fn pushed(entry: &Entry) -> bool {
    entry.pull_request.is_some() || entry.pending_push.is_some() || entry.agent_pushed.is_some()
}

/// What [`merge_for_keep`] found, with the fingerprint Keep then checks.
/// `Ready` and `Held` are told apart by what happened, never by whether
/// the fingerprint moved: a part that clashes with nothing, or already
/// holds the project's changes, is ready with the very fingerprint the
/// person or the lead read (an earlier answer by fingerprint alone held
/// such parts as clashing, 2026-12-11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ForKeep {
    /// Every file Keep copies lands whole: none clashes with the
    /// project, or the project's changes merged in cleanly.
    Ready(Option<String>),
    /// Files the project changed too could not be merged here (the same
    /// lines, a binary file, a pushed part, a protected file the person
    /// ticked, a copy that changed meanwhile): the person's Keep leaves
    /// them out for the person; Ovra's and the lead's wait.
    Held(Option<String>),
}

impl ForKeep {
    /// The fingerprint Keep checks, whatever was found.
    pub(crate) fn fingerprint(self) -> Option<String> {
        match self {
            Self::Ready(f) | Self::Held(f) => f,
        }
    }
}

/// Before a part's Keep: when the project moved on in files the part
/// changed, brings the project's changes in (`update`) if they merge
/// cleanly, so Keep copies every file the person reviewed. Answers the
/// fingerprint Keep then checks: `reviewed` itself when nothing came in.
///
/// Runs after Keep's own checks that write nothing, so a refused Keep never
/// leaves a merge behind. The merge is bound to what the person reviewed at
/// both ends: `update` checks `reviewed` against the snapshot it merges,
/// and the answer is the merged commit's own fingerprint, so a write to the
/// copy after the merge makes Keep refuse. When the parts do not merge
/// (the same lines changed on both sides, a binary file, the direct
/// agent's undecided files) nothing is written and Keep goes on as before:
/// it leaves those files out for the person to choose. With
/// `combine_by_agent` (Ovra's or the lead's own Keep) clashing lines go to
/// the part's agent to combine instead ([`combine`]), and Keep is refused
/// until it asks for review again.
pub(super) async fn merge_for_keep(
    core: &Core,
    id: &ReviewId,
    reviewed: Option<String>,
    include_protected: bool,
    combine_by_agent: bool,
) -> Result<ForKeep> {
    let entry = review::find(core, id)?;
    let held = || Ok(ForKeep::Held(reviewed.clone()));
    // Whatever Keep itself refuses, it refuses with its own words.
    let Some(expected) = reviewed.clone() else {
        return held();
    };
    // Only a part of a split task merges (`merges`); anything else keeps
    // as it always did, without a look at the project.
    if !applies(core, &entry) || !merges(core, &entry) || review::busy(core, &entry.session) {
        return held();
    }
    let root = core.root(&entry.project)?;
    let worktrees = core.worktrees();
    let (files, now, _) = review::listed(core, &entry, None).await?;
    if now.as_ref() != Some(&expected) {
        return held();
    }
    let main = worktrees.look(root.clone()).await?;
    let moved = worktrees
        .diff(root.clone(), entry.workspace.base.clone(), main)
        .await?;
    let changed = paths(&moved);
    let clashing: Vec<_> = files
        .iter()
        .filter(|f| {
            std::iter::once(f.path.as_str())
                .chain(f.from.as_deref())
                .any(|p| changed.contains(p))
        })
        .collect();
    if clashing.is_empty() {
        return Ok(ForKeep::Ready(reviewed));
    }
    // A protected file lands only as it was seen: merged, it would be a
    // version nobody looked at. Keep then leaves it out, as before.
    // Ticked, any file may be one (the hooks folder is marked only by
    // approve), so the person's ticked Keep never merges. Ovra's and the
    // lead's Keep hold only when a protected file itself clashes: a merge
    // rewrites only clashing files, so any other lands as written.
    if include_protected {
        if !combine_by_agent {
            return held();
        }
        let item = review::item(core, &entry).await?;
        let protected = |path: &str| {
            files
                .iter()
                .chain(&item.files)
                .any(|f| f.protected && (f.path == path || f.from.as_deref() == Some(path)))
        };
        let names = |f: &&crate::protocol::review::FileChange| {
            std::iter::once(f.path.clone()).chain(f.from.clone())
        };
        if clashing.iter().flat_map(names).any(|p| protected(&p)) {
            return held();
        }
    }
    match update_checked(core, id, false, Some(&expected)).await {
        Ok(Outcome {
            merged: Some(merged),
            ref conflicts,
            ..
        }) if conflicts.is_empty() => {
            let entry = review::find(core, id)?;
            Ok(ForKeep::Ready(
                review::listed(core, &entry, Some(&merged)).await?.1,
            ))
        }
        // The same lines changed on both sides, and no person is at Keep:
        // the part's agent combines them, rather than the person later
        // picking one side and losing the other (transcript review
        // 2026-12-08, item 2).
        Ok(Outcome {
            written: false,
            ref conflicts,
            ..
        }) if combine_by_agent && !conflicts.is_empty() => {
            combine(core, id, &expected, conflicts).await?;
            held()
        }
        // Nothing came in after all: the project is where the part began.
        Ok(Outcome {
            written: false,
            ref conflicts,
            ..
        }) if conflicts.is_empty() => Ok(ForKeep::Ready(reviewed)),
        // Nothing was written: Keep checks and copies as it always did.
        Ok(_) => held(),
        Err(e) => {
            tracing::debug!(review = %id.0, "a part's Keep did not merge: {e}");
            held()
        }
    }
}

/// What a part's agent hears when its files and the project's met.
const COMBINE: &str = "Keep the project's changes and yours, then call `request_review` again; Ovra keeps it after that.";

/// Brings the project's changes into the part's copy with git's conflict
/// markers where both sides changed the same lines, and has its agent
/// (resumed if it stopped: it is a part of the person's task) combine
/// them. Answers the refusal Keep gives meanwhile; the item waits for the
/// agent's next `request_review`, and Keep for files free of markers
/// ([`still_combining`]). When the copy cannot be updated, answers `Ok`
/// and Keep leaves those files out as before; when the agent cannot be
/// told (no room for another agent), the item says so and the note goes
/// with the person's next comment.
async fn combine(core: &Core, id: &ReviewId, expected: &str, conflicts: &[String]) -> Result<()> {
    let Ok(outcome) = update_checked(core, id, true, Some(&expected.to_owned())).await else {
        return Ok(());
    };
    if !outcome.written {
        return Ok(());
    }
    let entry = review::update(core, id, |e| {
        e.requested = false;
        e.combining = conflicts.to_vec();
    })?;
    let note = format!("{} {COMBINE}", entry.updates.note_by("Ovra"));
    let told =
        review::continue_session(core, &entry.session, vec![(note, MessageFrom::Ovra)]).await;
    if let Err(e) = told {
        let files = conflicts.to_vec();
        review::update(core, id, |e| e.held = Some(Held::Clash { files }))?;
        return Err(e);
    }
    review::update(core, id, |e| {
        e.updates = Updates::default();
        e.held = None;
    })?;
    Err(conflict(format!(
        "{} changed on the same lines here and in the project; its agent combines both now and asks for review again",
        conflicts.join(", ")
    )))
}

/// Of the files `entry`'s agent was told to combine, those that still hold
/// a conflict marker line in its copy; the list forgets the rest. A file
/// too large to read counts as still marked.
pub(super) async fn still_combining(core: &Core, entry: &Entry) -> Result<Vec<String>> {
    if entry.combining.is_empty() {
        return Ok(Vec::new());
    }
    let worktrees = core.worktrees();
    let dir = entry.workspace.dir.clone();
    let now = worktrees.look(dir.clone()).await?;
    let mut marked = Vec::new();
    for path in &entry.combining {
        let file = worktrees
            .read(dir.clone(), now.clone(), RelPath::parse(path)?, MARKER_READ)
            .await?;
        let held = file.is_some_and(|f| {
            f.bytes.is_none_or(|b| {
                b.split(|c| *c == b'\n')
                    .any(|l| l.starts_with(b"<<<<<<<") || l.starts_with(b">>>>>>>"))
            })
        });
        if held {
            marked.push(path.clone());
        }
    }
    if marked.len() != entry.combining.len() {
        let left = marked.clone();
        review::update(core, &entry.id, |e| e.combining = left)?;
    }
    Ok(marked)
}

/// The most of a combined file read for markers.
const MARKER_READ: u64 = 4 << 20;

/// Looks at the project's checkout once for all of `entries` that can be
/// behind, and fills their items.
pub(super) async fn fill_all(core: &Core, entries: &[Entry], items: &mut [ReviewItem]) {
    let Some(first) = entries.iter().find(|e| applies(core, e)) else {
        return;
    };
    let Ok(root) = core.root(&first.project) else {
        return;
    };
    let looks = core.orchestration_state().looks();
    let Ok(main) = looks.shown(core.worktrees(), &root).await else {
        return;
    };
    for (entry, item) in entries.iter().zip(items.iter_mut()) {
        fill(core, entry, item, &root, &main).await;
    }
}

/// What `review.update` did.
pub(super) struct Outcome {
    pub(super) item: ReviewItem,
    pub(super) files: u32,
    pub(super) conflicts: Vec<String>,
    pub(super) written: bool,
    /// The merged commit that was written, when something was.
    pub(super) merged: Option<String>,
}

/// `review.update` that wrote nothing: the item as it is, against `main`.
async fn unchanged(
    core: &Core,
    entry: &Entry,
    root: &Path,
    main: &str,
    conflicts: Vec<String>,
) -> Result<Outcome> {
    let mut item = review::item(core, entry).await?;
    fill(core, entry, &mut item, root, main).await;
    Ok(Outcome {
        item,
        files: 0,
        conflicts,
        written: false,
        merged: None,
    })
}

/// `review.update`.
pub(super) async fn update(core: &Core, id: &ReviewId, conflicts_ok: bool) -> Result<Outcome> {
    update_checked(core, id, conflicts_ok, None).await
}

/// `review.update`; with `expected`, only if the worker's files in the
/// snapshot it merges are what the person reviewed (that fingerprint).
async fn update_checked(
    core: &Core,
    id: &ReviewId,
    conflicts_ok: bool,
    expected: Option<&String>,
) -> Result<Outcome> {
    let entry = review::find(core, id)?;
    if entry.mode != SessionMode::Isolated {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "only a worker's copy can be updated from the project",
        ));
    }
    if entry.state != ReviewState::Open {
        return Err(conflict(
            "only an open review can be updated from the project",
        ));
    }
    if review::busy(core, &entry.session) {
        return Err(conflict(
            "The agent is still working on these changes. Bring in project changes once it finishes.",
        ));
    }
    // What came in would reach a pull request unseen: the next push picks
    // from the last pushed snapshot, which lacks it.
    if entry.pull_request.is_some() || entry.pending_push.is_some() || entry.agent_pushed.is_some()
    {
        return Err(conflict(
            "this work was pushed already; update its branch on GitHub instead",
        ));
    }
    // Its task lands on a pull request, built on the remote's base: the
    // folder's changes would reach it unseen.
    if super::land::may_land(core, &entry) {
        return Err(conflict(
            "this task's work goes to a pull request; it is built on the remote's branch, \
             not on the project folder",
        ));
    }
    let root = core.root(&entry.project)?;
    review::servers_stopped(core, &entry.session).await?;
    let ws = entry.workspace.clone();
    let worktrees = core.worktrees();
    let mine = worktrees.snapshot(ws.dir.clone()).await?;
    if let Some(expected) = expected {
        let (_, now, _) = review::listed(core, &entry, Some(&mine)).await?;
        if now.as_ref() != Some(expected) {
            return Err(conflict(
                "the worker's files changed since you looked at them; review them again",
            ));
        }
    }
    let main = worktrees.snapshot(root.clone()).await?;
    let came = worktrees
        .diff(root.clone(), ws.base.clone(), main.clone())
        .await?;
    if came.is_empty() {
        return unchanged(core, &entry, &root, &main, Vec::new()).await;
    }
    // The direct agent's changes are not decided yet: they must not become
    // the worker's base, out of sight in its diff.
    let touched = review::direct_touched(core, &entry.project).await;
    let held: Vec<&str> = paths(&came)
        .into_iter()
        .filter(|p| touched.contains(*p))
        .collect();
    if !held.is_empty() {
        return Err(conflict(format!(
            "the agent working in your project changed {} and that is not decided yet; keep or discard its review first",
            held.join(", ")
        )));
    }
    let merged = worktrees
        .merge(root.clone(), ws.base.clone(), mine.clone(), main.clone())
        .await?;
    if !merged.whole.is_empty() {
        return Err(conflict(format!(
            "{} changed on both sides and cannot be merged line by line (a binary file, or one side deleted it); copy the version you want by hand",
            merged.whole.join(", ")
        )));
    }
    if !merged.conflicts.is_empty() && !conflicts_ok {
        return unchanged(core, &entry, &root, &main, merged.conflicts).await;
    }
    let written = worktrees
        .diff(ws.dir.clone(), mine.clone(), merged.commit.clone())
        .await?;
    let written: Vec<RelPath> = paths(&written)
        .into_iter()
        .map(RelPath::parse)
        .collect::<Result<_>>()?;
    let skipped = worktrees
        .apply(
            merged.commit.clone(),
            mine.clone(),
            ws.dir.clone(),
            written.clone(),
        )
        .await?;
    let came: BTreeSet<String> = paths(&came).into_iter().map(str::to_owned).collect();
    let files = u32::try_from(came.len()).unwrap_or(u32::MAX);
    // Only if the item is still what this update read: an approve or
    // another update meanwhile owns the base now.
    let mut stale = false;
    let entry = if skipped.is_empty() {
        review::update(core, id, |e| {
            if e.state != ReviewState::Open || e.workspace.base != ws.base {
                stale = true;
                return;
            }
            e.workspace.base = main.clone();
            // What came in is not the agent's last step.
            e.step = None;
            e.updates.files.extend(came);
            e.updates.conflicts.extend(merged.conflicts.iter().cloned());
        })?
    } else {
        entry
    };
    if stale || !skipped.is_empty() {
        // All or nothing: what was written goes back to the worker's version.
        let back: Vec<RelPath> = written
            .into_iter()
            .filter(|p| !skipped.iter().any(|s| s == p.as_str()))
            .collect();
        let left = worktrees
            .apply(mine, merged.commit.clone(), ws.dir.clone(), back)
            .await?;
        let mut why = if stale {
            "the review changed while it was being updated; look at it again".to_owned()
        } else {
            format!(
                "nothing was brought in: these files could not be written safely (the worker changed them meanwhile, or they are not plain files): {}",
                skipped.join(", ")
            )
        };
        if !left.is_empty() {
            why.push_str(&format!(
                ". These files changed again meanwhile and still hold the merged version: {}",
                left.join(", ")
            ));
        }
        return Err(conflict(why));
    }
    let mut item = review::item(core, &entry).await?;
    if let Ok(now) = worktrees.look(root.clone()).await {
        fill(core, &entry, &mut item, &root, &now).await;
    }
    Ok(Outcome {
        item,
        files,
        conflicts: merged.conflicts,
        written: true,
        merged: Some(merged.commit),
    })
}
