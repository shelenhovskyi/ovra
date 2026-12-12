//! Ovra keeps a task's changes for the person (`docs/specs/auto-keep.md`):
//! with "Keep changes: Automatically", on by default, an item whose agent
//! asked for review is kept once its turn ended and the project's check
//! passed, as the person's own Keep would (no commit, so Undo works until
//! a commit takes the files in). Anything that needs a person's eyes stops
//! it, and the item waits as before: a failed or stale check, protected
//! files or git config, a file the project changed too, a weakened test or
//! check (an edited test that lost no assertion does not count), a
//! question to the person on the task's board, several attempts at one
//! prompt, a task across repositories, an item the person took in hand.
//! Work its agent says it did not check goes back to it once first.
//! At Auto and above protected files are kept with the rest (owner,
//! 2026-12-08).

use super::{State, behind, board, check, review};
use crate::Core;
use crate::protocol::agents::{MessageFrom, SessionId, SessionMode};
use crate::protocol::coordinator::Decides;
use crate::protocol::policy::AccessLevel;
use crate::protocol::review::{ChangedBy, Held, ReviewId, ReviewState};

/// What an agent hears when its summary says it did not check its work.
const CHECK_FIRST: &str = "Ovra: your summary says you did not check this work, so it is not \
     kept yet. Check it now: run the tests or steps that show it works; for a bug, see it \
     happen before your fix and not after (hiding it is no fix). Then call `request_review` \
     again with what you saw under `Checked:`, or why nothing can be run for it. Ovra keeps \
     it after that.";

/// Whether `summary`'s `Checked:` line says the work was not checked
/// ("Not checked", "Not reproduced", "None"; agents/roles/worker.md).
fn unchecked(summary: Option<&str>) -> bool {
    summary.is_some_and(|s| {
        s.lines()
            .filter_map(|l| {
                l.trim_start_matches(|c: char| c == '-' || c == '*' || c.is_whitespace())
                    .strip_prefix("Checked:")
            })
            .any(|c| {
                let first = c
                    .split(|c: char| !c.is_ascii_alphabetic())
                    .find(|w| !w.is_empty());
                first.is_some_and(|w| {
                    ["not", "no", "none", "nothing"].contains(&w.to_ascii_lowercase().as_str())
                })
            })
    })
}

/// Looks whether `session`'s item can be kept now, in the background.
pub(super) fn consider(core: &Core, session: &SessionId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let (core, session) = (core.clone(), session.clone());
    runtime.spawn(async move { run(&core, &session).await });
}

/// [`consider`] for every item that waits for review, once the person
/// turned the setting on.
pub(super) fn all(core: &Core) {
    let sessions: Vec<SessionId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|r| r.requested && r.state == ReviewState::Open)
            .map(|r| r.session.clone())
            .collect()
    };
    for session in sessions {
        consider(core, &session);
    }
}

pub(super) async fn run(core: &Core, session: &SessionId) {
    let Some(entry) = review::of_session(core, session) else {
        return;
    };
    // Never into a project agents only read (ADR 0038): what is left there
    // waits for the person's own Keep.
    let linked = super::linked_projects(core, session);
    if core.read_only(&entry.project) || linked.iter().any(|(p, _)| core.read_only(p)) {
        return;
    }
    // How much the project's Coordinator decides (ADR 0028): Asks you
    // leaves every Keep to the person, On its own keeps what passes.
    let on = match super::coordinator::decides(core, &entry.project) {
        Decides::Asks => false,
        Decides::Alone => true,
        Decides::Balanced => core
            .project_store()
            .agent_settings()
            .is_ok_and(|s| !s.review_each),
    };
    if !on {
        return;
    }
    // A turn's end and its check's end may both ask: Keep itself lets one
    // through ([`review::keep`]).
    let id = entry.id.clone();
    let held = match keep_if_ready(core, &entry).await {
        Ok(held) => held,
        // What an earlier look found still stands.
        Err(e) => {
            tracing::debug!(review = %id.0, "not kept automatically: {}", e.message);
            return;
        }
    };
    // The bar names what held it, until a later look finds otherwise.
    if review::find(core, &id).is_ok_and(|now| now.state == ReviewState::Open && now.held != held) {
        let _ = review::update(core, &id, |e| e.held = held);
    }
}

/// Forgets every reason, once the person keeps changes themselves.
pub(super) fn forget(core: &Core) {
    let held: Vec<ReviewId> = {
        let state = core.orchestration_state();
        let guard = state.lock();
        guard
            .reviews
            .iter()
            .filter(|r| r.held.is_some())
            .map(|r| r.id.clone())
            .collect()
    };
    for id in held {
        let _ = review::update(core, &id, |e| e.held = None);
    }
}

/// Keeps `entry` if nothing in it needs the person; otherwise answers what
/// does, or `None` when it is not Ovra's to keep (yet).
async fn keep_if_ready(core: &Core, entry: &review::Entry) -> super::Result<Option<Held>> {
    let ready = {
        let state = core.orchestration_state();
        let guard = state.lock();
        waits_for_nobody(&guard, entry)
    };
    // A part's turn end still read may yet lose its request (ADR 0042
    // decision 8): Ovra keeps only on a request that stands.
    if !ready || review::busy(core, &entry.session) || super::parts::ending(core, &entry.session) {
        return Ok(None);
    }
    // Read once: the fingerprint Keep checks names these very files.
    let (files, fingerprint, tree) = review::listed(core, entry, None).await?;
    if !files.iter().any(|f| f.by != ChangedBy::Outside) {
        return Ok(None);
    }
    // At Auto and above the person gave the task their own reach: its
    // protected files (CLAUDE.md, AGENTS.md, agent settings) are kept with
    // the rest, as Claude itself would write them (owner, 2026-12-08), and
    // so are git files an agent no sandbox held changed. Blocked files
    // never land.
    let as_person = crate::agents::decides_at(core, &entry.session) >= Some(AccessLevel::Auto);
    let holds = |f: &crate::protocol::review::FileChange| f.blocked || (f.protected && !as_person);
    if files.iter().any(holds) {
        return Ok(Some(Held::Protected));
    }
    // The item marks a hooks folder inside the tree as protected too.
    let mut item = review::item(core, entry).await?;
    let git = !item.git_changes.is_empty() || item.git_unchecked;
    if git && !review::as_the_person(core, entry) {
        return Ok(Some(Held::Git));
    }
    if item.files.iter().any(holds) {
        return Ok(Some(Held::Protected));
    }
    let include_protected = as_person && files.iter().chain(&item.files).any(|f| f.protected);
    // The check before Keep, when the project sets one, found nothing in
    // these very files (ADR 0033); one that runs or waits looks again
    // when it ends.
    match super::checker::gate(core, entry, fingerprint.as_ref()).await {
        super::checker::Gate::NotSet | super::checker::Gate::Passed => {}
        super::checker::Gate::Waits => return Ok(None),
        super::checker::Gate::Held => return Ok(Some(Held::Checker)),
    }
    // The project's check, when it has one, passed on these very files. A
    // run that went (the agent worked again, Ovra restarted) passed nothing.
    let root = core.root(&entry.project)?;
    match check::defined(core.fs_service(), &root).await {
        Ok(false) => {}
        Ok(true) => {
            // No run yet says nothing: its end looks again.
            match review::find(core, &entry.id)?.check {
                Some(c) if c.lets_keep(core, entry, tree.as_ref()).await => {}
                Some(_) => return Ok(Some(Held::Check)),
                None => return Ok(None),
            }
        }
        Err(_) => return Ok(None),
    }
    // Where the work lands decides whether the folder matters to it: a
    // task that lands on a pull request is never behind the folder.
    let Ok(landing) = super::land::wanted(core, entry).await else {
        return Ok(None);
    };
    // Below Auto, or on a remote machine whose git pushes with that
    // machine's login, the task's first push waits for the person's Keep.
    let on_own = as_person && !core.on_remote_machine();
    if landing.is_some_and(|l| !on_own && !super::land::ovra_may_push(core, entry, &l)) {
        return Ok(Some(Held::Push));
    }
    if let Ok(main) = core.worktrees().look(root.clone()).await {
        behind::fill(core, entry, &mut item, &root, &main).await;
    }
    if let Some(w) = super::warnings::holding(&super::warnings::of(core, entry).await?) {
        return Ok(Some(Held::Tests {
            warning: Some(w.clone()),
        }));
    }
    // Lines its agent was told to combine still hold conflict markers.
    let marked = behind::still_combining(core, entry).await?;
    if !marked.is_empty() {
        return Ok(Some(Held::Clash { files: marked }));
    }
    let mut fingerprint = fingerprint;
    if let Some(behind) = item.behind.as_ref().filter(|b| !b.clashes.is_empty()) {
        // A file the project changed too: only a part whose Keep merges
        // goes on, once the project's changes merged in cleanly.
        let clash = Some(Held::Clash {
            files: behind.clashes.clone(),
        });
        if !behind.merges {
            return Ok(clash);
        }
        // Held only for what did not merge, never because the fingerprint
        // stayed: a part that already holds the project's changes is ready.
        match behind::merge_for_keep(
            core,
            &entry.id,
            fingerprint.clone(),
            include_protected,
            true,
        )
        .await?
        {
            behind::ForKeep::Ready(merged) => fingerprint = merged,
            behind::ForKeep::Held(_) => return Ok(clash),
        }
    }
    // Work its agent says it did not check goes back to it once, so a
    // fix is seen to work before it is kept; kept after that either way.
    if unchecked(entry.summary.as_deref()) && !entry.asked_to_check {
        review::update(core, &entry.id, |e| e.asked_to_check = true)?;
        // An agent that is stopping or gone simply misses the note.
        let _ = crate::agents::send(
            &core.agents_ctx(),
            entry.session.clone(),
            vec![(CHECK_FIRST.to_owned(), MessageFrom::Ovra)],
        );
        return Ok(None);
    }
    let choice = review::Keep {
        commit: None,
        fingerprint,
        include_protected,
        auto: true,
        words: None,
    };
    review::keep(core, &entry.id, choice).await?;
    Ok(None)
}

/// What can be read from the state alone: an open worker item that asked
/// for review, of a task Ovra may keep for, with no check running and no
/// question to the person.
pub(super) fn waits_for_nobody(state: &State, entry: &review::Entry) -> bool {
    if entry.mode != SessionMode::Isolated
        || entry.state != ReviewState::Open
        || !entry.requested
        || entry.manual
        // Conflict markers of a merge still in the worktree are not work.
        || entry.merging.is_some()
        || running(state, &entry.session, &entry.id)
        || super::checker::running(state, &entry.id)
    {
        return false;
    }
    let Some(task) = state
        .tasks
        .iter()
        .find(|t| t.workers.iter().any(|w| w.session == entry.session))
    else {
        return false;
    };
    // Several attempts at one prompt: the person picks one.
    let attempts = task.attempt_of.is_some()
        || state
            .tasks
            .iter()
            .any(|t| t.attempt_of.as_ref() == Some(&task.id));
    // The person stopped the task: it waits for them.
    !attempts
        && !task.ended
        && !task
            .workers
            .iter()
            .any(|w| w.session == entry.session && !w.repos.is_empty())
        && board::open_question_in(state, &task.id).is_none()
}

/// The item's check has not finished: its end looks again.
fn running(state: &State, session: &SessionId, review: &ReviewId) -> bool {
    state
        .checks
        .get(session)
        .is_some_and(|run| run.unfinished_for(review))
}

#[cfg(test)]
mod tests {
    use super::unchecked;

    #[test]
    fn a_checked_line_that_says_not_is_unchecked() {
        for s in [
            "Done: x\nChecked: Not checked\nLeft: Nothing",
            "- Checked: not reproduced, the animation only runs on a device.",
            "Checked: None.",
        ] {
            assert!(unchecked(Some(s)), "{s}");
        }
        for s in [
            "Done: x\nChecked: the bounce test failed before the fix and passes now.",
            "Done: x\nLeft: Not checked elsewhere",
            "done",
        ] {
            assert!(!unchecked(Some(s)), "{s}");
        }
        assert!(!unchecked(None));
    }
}
