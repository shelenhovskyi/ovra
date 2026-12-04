//! Questions the project's rules settle (`docs/specs/deferred-questions.md`,
//! "Settled by the project's rules"): when a task asks the person a question
//! with options, the Coordinator reads the project's rules files and, when
//! one rule plainly settles it, answers it at once for the person and says
//! so in its conversation, with the rule. Questions marked `must_answer`,
//! approvals and Keep or Discard always wait for the person.

use super::{answer, board, coordinator, tasks};
use crate::Core;
use crate::protocol::board::{BoardEntry, EntryBody, EntryId, Recipient};
use crate::protocol::coordinator::Said;
use crate::protocol::orchestration::TaskId;
use crate::untrusted::untrusted;

/// What the Coordinator is told before the rules and the question.
const PROMPT: &str = include_str!("../../../../agents/roles/coordinator-rules.md");

/// The shortest rule the answer may rely on, in characters: a few words
/// could be found in any file.
const MIN_RULE: usize = 12;

/// Looks for a rule that settles `entry`, a question just asked on `task`,
/// in the background: one with options that only the person need not
/// answer.
pub(super) fn spawn(core: &Core, task: &TaskId, entry: &BoardEntry) {
    let EntryBody::Question {
        to: Recipient::Person,
        choices,
        ..
    } = &entry.body
    else {
        return;
    };
    if choices.must_answer || choices.options.is_empty() {
        return;
    }
    // Asks you (ADR 0028): the person answers the tasks' questions.
    if tasks::find(core, task).is_ok_and(|t| {
        coordinator::decides(core, &t.project) == crate::protocol::coordinator::Decides::Asks
    }) {
        return;
    }
    let (core, task, id) = (core.downgrade(), task.clone(), entry.id.clone());
    tokio::spawn(async move {
        if let Some(core) = core.upgrade() {
            settle(&core, &task, &id).await;
        }
    });
}

async fn settle(core: &Core, task: &TaskId, id: &EntryId) {
    let Ok(entry) = tasks::find(core, task) else {
        return;
    };
    let project = entry.project;
    let Ok(found) = core.project_store().get(&project) else {
        return;
    };
    let files = answer::rules_files(core, &found.root).await;
    if files.is_empty() {
        return;
    }
    let Some(asked) = board::open_questions(core, &project)
        .into_iter()
        .find(|q| &q.task == task && &q.id == id)
    else {
        return;
    };
    let options: String = asked
        .choices
        .options
        .iter()
        .enumerate()
        .map(|(n, option)| format!("{}. {}\n", n + 1, untrusted("agent", option)))
        .collect();
    let prompt = format!(
        "{PROMPT}\n{}\n<question>\n{}\nOptions:\n{options}</question>\n",
        answer::marked(&files),
        untrusted("agent", &asked.text),
    );
    let ctx = core.agents_ctx();
    let Ok(reply) = crate::agents::answer_once(
        &ctx,
        &project,
        None,
        prompt,
        Default::default(),
        Box::new(|_| {}),
    )
    .await
    else {
        return;
    };
    let Some((option, rule)) = parsed(&reply) else {
        return;
    };
    // The rule must be the person's own words, found in a rules file: an
    // agent's question cannot make one up.
    if rule.chars().count() < MIN_RULE || !files.iter().any(|(_, text)| found_in(text, &rule)) {
        return;
    }
    let Some(option) = option.checked_sub(1) else {
        return;
    };
    let Ok(answer) = board::answer_by_rule(core, task, id, option, &rule) else {
        return;
    };
    let said = Said::Decided {
        task: task.clone(),
        session: asked.session,
        question: asked.text,
        answer,
        rule,
    };
    coordinator::say(core, &project, said);
}

/// `OPTION 2` and `RULE <words>` on the first two lines; anything else
/// (`NONE`) settles nothing.
fn parsed(reply: &str) -> Option<(usize, String)> {
    let mut lines = reply.trim().lines().map(|l| l.trim().trim_matches('`'));
    let option = lines.next()?.strip_prefix("OPTION ")?.trim().parse().ok()?;
    let rule = lines.next()?.strip_prefix("RULE ")?.trim();
    (!rule.is_empty()).then(|| (option, rule.to_owned()))
}

/// Whether `rule` is in `text`, whatever the spacing and line breaks.
fn found_in(text: &str, rule: &str) -> bool {
    let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    words(text).contains(&words(rule))
}

#[cfg(test)]
mod tests {
    use super::{found_in, parsed};

    #[test]
    fn an_option_and_a_rule_settle_it_and_anything_else_does_not() {
        assert_eq!(
            parsed("OPTION 2\nRULE Add permissive dependencies.\n"),
            Some((2, "Add permissive dependencies.".into()))
        );
        assert_eq!(
            parsed("`OPTION 1`\n`RULE Use tabs.`"),
            Some((1, "Use tabs.".into()))
        );
        assert_eq!(parsed("NONE"), None);
        assert_eq!(parsed("OPTION 2"), None);
        assert_eq!(parsed("OPTION x\nRULE a"), None);
        assert_eq!(parsed("OPTION 1\nRULE "), None);
    }

    #[test]
    fn a_rule_is_found_whatever_its_line_breaks() {
        let text = "# Rules\n\n- Add permissive\n  dependencies without asking.\n";
        assert!(found_in(
            text,
            "Add permissive dependencies without asking."
        ));
        assert!(!found_in(text, "Add any dependencies without asking."));
    }
}
