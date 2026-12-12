//! The merge question (`docs/specs/pr-first.md`, "The question"): the
//! first time a project's pull request is ready, green and mergeable while
//! `More.merge` is unset, Ovra asks the person once how to merge pull
//! requests there, and their answer sets it. Only the person answers it,
//! and only on the computer.

use super::super::{board, land};
use crate::Core;
use crate::protocol::board::{Choices, EntryId};
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;
use crate::protocol::team::MergeRule;

/// The question, as the spec words it.
const QUESTION: &str = "How should I merge pull requests here?";

/// The options, recommended first, with what each leads to and the rule
/// it sets.
const OPTIONS: [(&str, &str, MergeRule); 3] = [
    (
        "Merge when checks pass, ask me only for big or risky ones",
        "Big or risky pull requests wait for your Merge.",
        MergeRule::UnlessRisky,
    ),
    (
        "Always ask me before merging",
        "Every pull request waits for your Merge.",
        MergeRule::Ask,
    ),
    (
        "Merge everything that passes",
        "Every ready pull request whose checks pass merges by itself.",
        MergeRule::WhenGreen,
    ),
];

/// What Ovra says on a merge question settled elsewhere.
const SETTLED: &str = "Answered: the project's merge setting was chosen elsewhere.";

/// Asks the person on task `task`'s board how project `project` merges,
/// unless a merge question of the project waits for its answer already.
pub(super) fn ask(core: &Core, task: &TaskId, project: &ProjectId) {
    // Looked, asked and recorded as one step: two pull requests turning
    // green at once ask once.
    static ASKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _asking = ASKING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if waits(core, project) {
        return;
    }
    let choices = Choices {
        options: OPTIONS.iter().map(|o| o.0.to_owned()).collect(),
        consequences: OPTIONS.iter().map(|o| o.1.to_owned()).collect(),
        recommended: Some(0),
        must_answer: true,
        ..Choices::default()
    };
    // Recorded as it is asked, so no answer finds it unknown; a task
    // without a pull request is not asked.
    let record = |state: &mut super::super::State, id: &EntryId| {
        let landing = land::landing_in(state, task)
            .ok_or_else(|| super::super::conflict("this task has no pull request"))?;
        landing.asked = Some(id.clone());
        Ok(())
    };
    if let Err(e) = board::ovra_asks_person(core, task, QUESTION, choices, record) {
        tracing::warn!(error = %e.message, "could not ask how to merge");
    }
}

/// Whether `question` on task `task`'s board is Ovra's merge question.
/// Read from the landing alone, so it holds also once the item that held
/// the pull request is gone.
pub(in super::super) fn asks_how(core: &Core, task: &TaskId, question: &EntryId) -> bool {
    let mut state = core.orchestration_state().lock();
    land::landing_in(&mut state, task).is_some_and(|l| l.asked.as_ref() == Some(question))
}

/// The person answered task `task`'s merge question `question` with
/// `text`: a picked option sets its rule; their own words, which Ovra does
/// not read as a rule, set `ask`, so nothing merges unasked and the
/// question never comes again (they change it in More). The project's
/// other merge questions are settled, and its pull requests that wait to
/// merge are looked at again now.
pub(in super::super) fn answered_how(core: &Core, task: &TaskId, question: &EntryId, text: &str) {
    let Ok(task) = super::super::tasks::find(core, task) else {
        return;
    };
    let rule = OPTIONS
        .iter()
        .find(|o| o.0 == text.trim())
        .map_or(MergeRule::Ask, |o| o.2);
    if let Err(e) = crate::team::set_merge(core, &task.project, rule) {
        tracing::warn!(error = %e.message, "could not set how the project merges");
        return;
    }
    settled(core, &task.project, Some(question));
}

/// Project `project`'s merge setting is chosen: its open merge questions
/// other than `but` are answered, and the pull requests that wait to merge
/// are followed again from now, so a green one merges without waiting for
/// a slow poll.
pub(super) fn settled(core: &Core, project: &ProjectId, but: Option<&EntryId>) {
    for (task, asked, waits) in land::of_project(core, project) {
        if let Some(q) = asked.filter(|q| Some(q) != but)
            && board::waits_for_answer(core, &task, &q)
        {
            board::settle_ovras(core, &task, &q, SETTLED.to_owned());
        }
        if let Some(id) = waits {
            super::super::publish::follow(core, &id);
        }
    }
}

/// Project `project`'s merge setting was chosen in More or by an applied
/// SET line: a merge question that waits is settled at once, so no stale
/// card overrides that choice.
pub(in super::super) fn chosen_elsewhere(core: &Core, project: &ProjectId) {
    if waits(core, project) {
        settled(core, project, None);
    }
}

/// Whether the project has a merge question that waits for its answer.
pub(super) fn waits(core: &Core, project: &ProjectId) -> bool {
    land::of_project(core, project)
        .into_iter()
        .any(|(t, asked, _)| asked.is_some_and(|q| board::waits_for_answer(core, &t, &q)))
}
