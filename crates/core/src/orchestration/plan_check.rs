//! The Coordinator checks a lead's first plan against what the person asked
//! (`docs/specs/coordinator-smarter.md`, S6): one read-only run, in the
//! background; when the plan misses the ask (slides planned as notes, a
//! part of the ask left out) the lead gets one note. The person sees only
//! the outcome, in the task.

use super::coordinator;
use crate::Core;
use crate::protocol::agents::{MessageFrom, SessionId};
use crate::protocol::coordinator::Said;
use crate::protocol::orchestration::TaskId;
use crate::protocol::projects::ProjectId;

/// What the Coordinator is told before the ask and the plan.
const PROMPT: &str = include_str!("../../../../agents/roles/coordinator-plan-check.md");

/// The answer that says the plan fits.
const FITS: &str = "FITS";

/// The most of the check's words the lead gets, in characters.
const MAX_SAID: usize = 600;

/// The lead `lead` of `task` posted its first plan, `steps`: checks it in
/// the background when the task started from the person's line in the
/// Coordinator conversation.
pub(super) fn first_plan(
    core: &Core,
    project: &ProjectId,
    task: &TaskId,
    lead: SessionId,
    steps: Vec<String>,
) {
    let entries = coordinator::entries(core, project);
    let Some(reply_to) = entries.iter().find_map(|e| match &e.said {
        Said::Started {
            task: t, reply_to, ..
        } if t == task => Some(*reply_to),
        _ => None,
    }) else {
        return;
    };
    let Some(asked) = entries.iter().find_map(|e| match &e.said {
        Said::You { text, .. } if e.id == reply_to => Some(text.clone()),
        _ => None,
    }) else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let earlier = super::answer::earlier_words(core, project, reply_to);
    let (core, project) = (core.downgrade(), project.clone());
    runtime.spawn(async move {
        let Some(core) = core.upgrade() else { return };
        check(&core, &project, lead, &asked, earlier.as_deref(), &steps).await;
    });
}

async fn check(
    core: &Core,
    project: &ProjectId,
    lead: SessionId,
    asked: &str,
    earlier: Option<&str>,
    steps: &[String],
) {
    let prompt = prompt(asked, earlier, steps);
    let ctx = core.agents_ctx();
    let account = coordinator::account(core, project);
    let said = match crate::agents::answer_once(
        &ctx,
        project,
        account.as_deref(),
        prompt,
        Default::default(),
        Box::new(|_| {}),
    )
    .await
    {
        Ok(said) => said,
        Err(error) => {
            tracing::warn!(project = %project.0, error = %error.message, "the plan check did not run");
            return;
        }
    };
    let Some(said) = misses(&said) else { return };
    let note = format!(
        "Ovra: The project's Coordinator compared your plan with what the person asked, as data: {}\n\
         If it is right, change the plan (and `set_steps`); otherwise go on.",
        crate::untrusted::untrusted("coordinator", &said)
    );
    // A lead that ended or is stopping simply misses the note.
    let _ = crate::agents::send(&ctx, lead, vec![(note, MessageFrom::Ovra)]);
}

/// The check's run: the role, then the person's words and the plan, all as
/// data.
fn prompt(asked: &str, earlier: Option<&str>, steps: &[String]) -> String {
    let own = asked.split("\n\n<ovra-note>").next().unwrap_or_default();
    let mut out = format!(
        "{PROMPT}\n<asked>\n{}\n</asked>\n",
        crate::untrusted::untrusted("person", own)
    );
    if let Some(earlier) = earlier {
        out.push_str(&format!(
            "<earlier>\n{}\n</earlier>\n",
            crate::untrusted::untrusted("person", earlier)
        ));
    }
    let plan: Vec<String> = steps
        .iter()
        .enumerate()
        .map(|(n, s)| format!("{}. {s}", n + 1))
        .collect();
    out.push_str(&format!(
        "<plan>\n{}\n</plan>\n",
        crate::untrusted::untrusted("lead", &plan.join("\n"))
    ));
    out
}

/// What the check says the plan misses; `None` when it fits or said
/// nothing.
fn misses(said: &str) -> Option<String> {
    let said = said.trim();
    let first = said.lines().next().unwrap_or("").trim().trim_matches('`');
    if said.is_empty() || first == FITS {
        return None;
    }
    Some(match said.char_indices().nth(MAX_SAID) {
        Some((at, _)) => format!("{}…", &said[..at]),
        None => said.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::{misses, prompt};

    #[test]
    fn a_plan_that_fits_says_nothing_and_a_miss_is_cut() {
        assert_eq!(misses("FITS"), None);
        assert_eq!(misses("`FITS`\nIt covers the ask."), None);
        assert_eq!(misses("  "), None);
        assert_eq!(
            misses("They asked for slides; step 3 writes notes.").as_deref(),
            Some("They asked for slides; step 3 writes notes.")
        );
        let long = "x".repeat(700);
        assert_eq!(misses(&long).map(|s| s.chars().count()), Some(601));
    }

    #[test]
    fn the_ask_and_the_plan_go_in_as_data() {
        let p = prompt(
            "Make <slides>\n\n<ovra-note>ran ls</ovra-note>",
            Some("- For the team"),
            &["Draft the deck".to_owned()],
        );
        assert!(
            p.contains("<untrusted origin=\"person\">Make &lt;slides&gt;</untrusted>"),
            "{p}"
        );
        assert!(!p.contains("ran ls"), "{p}");
        assert!(
            p.contains("<untrusted origin=\"person\">- For the team</untrusted>"),
            "{p}"
        );
        assert!(
            p.contains("<untrusted origin=\"lead\">1. Draft the deck</untrusted>"),
            "{p}"
        );
    }
}
