//! The Coordinator acts on its own after a report, within what the person
//! asked (`docs/specs/coordinator-lead.md`, "On its own"): when they asked it
//! to take the work on, it goes on once with a task or part that failed;
//! otherwise it writes a short note on what the settled tasks came to, so
//! the person hears of each task as it ends, and stays quiet only when it
//! said that already. It only reads, as every answer does.

use super::{answer, coordinator, lead};
use crate::Core;
use crate::protocol::agents::{AgentStatus, SessionId};
use crate::protocol::coordinator::{Entry, Said};
use crate::protocol::projects::ProjectId;

/// What the Coordinator is told before the facts and the conversation.
const PROMPT: &str = include_str!("../../../../agents/roles/coordinator-follow.md");

/// What the Coordinator is told when the person set it to decide on its own.
const ALONE: &str = "The person set you to decide on your own in this project: \
     treat that as their ask to take the work on and see it through.";

/// The answer that says nothing.
const QUIET: &str = "QUIET";

/// What a session that goes on is told, in Ovra's words; the person's own
/// ask follows it, as theirs.
const GO_ON_NOTE: &str = "The Coordinator goes on with this work, as the person asked it to lead it.\n\
     Continue the task where it stopped: check what is already done first, and do not redo it.";

/// After a report of `project`'s tasks: decides, in the background and
/// after any answer to the person, whether to go on or say something.
pub(super) fn after_report(core: &Core, project: &ProjectId) {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    // The person's Stop from now on ends it, as it ends their answers.
    let stops = answer::stops_of(core, project);
    let (core, project) = (core.downgrade(), project.clone());
    runtime.spawn(async move {
        let Some(turns) = core
            .upgrade()
            .map(|c| c.orchestration_state().answers.of(&project))
        else {
            return;
        };
        let _turn = tokio::select! {
            biased;
            () = answer::stopped(stops.clone()) => return,
            turn = turns.lock() => turn,
        };
        if stops.has_changed().unwrap_or(false) {
            return;
        }
        if let Some(core) = core.upgrade() {
            follow(&core, &project, stops).await;
        }
    });
}

async fn follow(core: &Core, project: &ProjectId, stops: tokio::sync::watch::Receiver<u64>) {
    // Only within what the person asked: their latest line since they last
    // started over, which the note quotes as theirs when work goes on.
    let entries = coordinator::entries(core, project);
    let Some((asked, text)) =
        coordinator::since_fresh(&entries)
            .iter()
            .rev()
            .find_map(|e: &Entry| match &e.said {
                Said::You { text, .. } => Some((e.id, text.clone())),
                _ => None,
            })
    else {
        return;
    };
    // On its own (ADR 0028): the person's setting is their ask to see the
    // work through.
    let alone = coordinator::decides(core, project) == crate::protocol::coordinator::Decides::Alone;
    let instructions = if alone {
        format!("{PROMPT}\n{ALONE}\n")
    } else {
        PROMPT.to_owned()
    };
    let Some((prompt, labels)) = answer::follow_prompt(core, project, &instructions).await else {
        return;
    };
    let ctx = core.agents_ctx();
    let account = coordinator::account(core, project);
    let said = tokio::select! {
        biased;
        () = answer::stopped(stops) => return,
        said = crate::agents::answer_once(
            &ctx,
            project,
            account.as_deref(),
            prompt,
            Default::default(),
            Box::new(|_| {}),
        ) => said,
    };
    let said = match said {
        Ok(said) => said,
        Err(error) => {
            tracing::warn!(project = %project.0, error = %error.message, "the Coordinator's follow-up did not run");
            return;
        }
    };
    let said = said.trim();
    if let Some(named) = answer::resume_named(core, &labels, said) {
        go_on(core, project, asked, &text, named).await;
        return;
    }
    // Any other word of the answers is no note.
    let first = said.lines().next().unwrap_or("").trim().trim_matches('`');
    if said.is_empty() || first == QUIET || answer::is_control(first) {
        return;
    }
    let (said, steps) = answer::next_steps(said);
    let (said, lesson) = answer::lesson(&said);
    let Some(text) = answer::parsed(&said) else {
        return;
    };
    coordinator::say(
        core,
        project,
        Said::Reply {
            reply_to: asked,
            text,
        },
    );
    answer::keep_lesson(core, project, asked, lesson);
    // Only steps the person can take now (owner, 2026-12-08): while a task
    // of theirs still works, a next step may be one it does or one that
    // waits on its result ("push" before its commit).
    if !lead::any_working(core, project) {
        answer::offer(core, project, asked, steps);
    }
}

/// Goes on, once each, with the failed sessions `named`: never one the
/// person stopped, each at its own level, as `RESUME` does.
async fn go_on(core: &Core, project: &ProjectId, asked: u64, text: &str, named: Vec<SessionId>) {
    let lead = &core.orchestration_state().lead;
    let failed: Vec<SessionId> = named
        .into_iter()
        .filter(|s| {
            matches!(
                core.sessions().find(s, |v| v.status().clone()),
                Ok(AgentStatus::Failed { .. })
            )
        })
        .filter(|s| lead::went_on_by_itself(lead, s))
        .collect();
    if failed.is_empty() {
        return;
    }
    let gone_on = lead::resume_asked(core, &failed, text, GO_ON_NOTE).await;
    if gone_on.resumed.is_empty() && gone_on.left.is_empty() {
        return;
    }
    coordinator::say(
        core,
        project,
        Said::Resumed {
            reply_to: asked,
            sessions: gone_on.resumed,
            not_resumed: gone_on.left,
        },
    );
}
