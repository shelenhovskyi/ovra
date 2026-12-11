//! The Coordinator checks a lead's first plan against what the person asked
//! (`docs/specs/coordinator-smarter.md`, S6): one read-only run, in the
//! background; when the plan misses the ask (slides planned as notes, a
//! part of the ask left out) the lead gets one note. The person sees only
//! the outcome, in the task.

use super::coordinator;
use crate::Core;
use crate::protocol::agents::{AgentMessage, MessageFrom, SessionId};
use crate::protocol::coordinator::{Entry, Said};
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
    // Words the person typed straight into the task reach only its lead.
    let typed = core
        .sessions()
        .messages(&lead)
        .map(|(messages, _)| typed_words(&messages))
        .unwrap_or_default();
    let later = later_words(&entries, task, reply_to, typed);
    let (core, project) = (core.downgrade(), project.clone());
    runtime.spawn(async move {
        let Some(core) = core.upgrade() else { return };
        let words = Words {
            asked: &asked,
            earlier: earlier.as_deref(),
            later: later.as_deref(),
        };
        check(&core, &project, lead, &words, &steps).await;
    });
}

async fn check(
    core: &Core,
    project: &ProjectId,
    lead: SessionId,
    words: &Words<'_>,
    steps: &[String],
) {
    let prompt = prompt(words, steps);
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

/// The person's words the plan is checked against.
struct Words<'a> {
    /// The line the task started from.
    asked: &'a str,
    /// Their lines before it.
    earlier: Option<&'a str>,
    /// Their lines after it that went to this task (passed on, or answering
    /// its questions), oldest first: they may change or replace the ask.
    later: Option<&'a str>,
}

/// The person's own words in the lead's transcript after its first
/// message (the ask itself), with when Ovra got each: typed into the task
/// or passed on by the Coordinator.
fn typed_words(messages: &[AgentMessage]) -> Vec<(u64, String)> {
    messages
        .iter()
        .filter_map(|m| match m {
            AgentMessage::UserText {
                text,
                from: MessageFrom::Person,
                at_ms,
            } => Some((at_ms.unwrap_or(u64::MAX), own(text).to_owned())),
            _ => None,
        })
        .skip(1)
        .filter(|(_, text)| !text.is_empty())
        .collect()
}

/// A line without the notes Ovra adds to it (attached files and the like).
fn own(text: &str) -> &str {
    text.split("\n\n<ovra-note>")
        .next()
        .unwrap_or_default()
        .trim()
}

/// The person's lines after `reply_to` that went to `task`, oldest first:
/// those passed on or answering its questions from the Coordinator
/// conversation, and `typed`, the lead's own (see [`typed_words`]), each
/// once.
fn later_words(
    entries: &[Entry],
    task: &TaskId,
    reply_to: u64,
    typed: Vec<(u64, String)>,
) -> Option<String> {
    let to_task = |said: &Said| match said {
        Said::Forwarded {
            reply_to, task: t, ..
        } if t == task => Some(*reply_to),
        Said::Answered {
            reply_to, answers, ..
        } if answers.iter().any(|a| a.task == *task) => Some(*reply_to),
        _ => None,
    };
    let ids: Vec<u64> = entries
        .iter()
        .filter_map(|e| to_task(&e.said))
        .filter(|id| *id > reply_to)
        .collect();
    let mut lines: Vec<(u64, String)> = entries
        .iter()
        .filter(|e| ids.contains(&e.id))
        .filter_map(|e| match &e.said {
            Said::You { text, .. } => {
                let own = own(text);
                (!own.is_empty()).then(|| (e.at_ms, own.to_owned()))
            }
            _ => None,
        })
        .collect();
    for (at, text) in typed {
        if !lines.iter().any(|(_, seen)| *seen == text) {
            lines.push((at, text));
        }
    }
    // Stable: lines at one time keep their order.
    lines.sort_by_key(|(at, _)| *at);
    let lines: Vec<String> = lines.into_iter().map(|(_, l)| format!("- {l}")).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The check's run: the role, then the person's words and the plan, all as
/// data.
fn prompt(words: &Words<'_>, steps: &[String]) -> String {
    let own = own(words.asked);
    let mut out = format!(
        "{PROMPT}\n<asked>\n{}\n</asked>\n",
        crate::untrusted::untrusted("person", own)
    );
    for (tag, said) in [("earlier", words.earlier), ("later", words.later)] {
        if let Some(said) = said {
            out.push_str(&format!(
                "<{tag}>\n{}\n</{tag}>\n",
                crate::untrusted::untrusted("person", said)
            ));
        }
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
    use super::{Words, later_words, misses, prompt, typed_words};
    use crate::protocol::agents::{AgentMessage, MessageFrom, SessionId};
    use crate::protocol::coordinator::{Entry, QuestionAnswer, Said};
    use crate::protocol::orchestration::TaskId;

    fn entry(id: u64, said: Said) -> Entry {
        Entry {
            id,
            at_ms: 0,
            said,
            reactions: Vec::new(),
        }
    }

    fn you(id: u64, text: &str) -> Entry {
        let text = text.into();
        entry(
            id,
            Said::You {
                text,
                context: Vec::new(),
                edited: false,
            },
        )
    }

    #[test]
    fn the_persons_later_words_to_the_task_go_in_and_others_do_not() {
        let (task, other) = (TaskId("t1".into()), TaskId("t2".into()));
        let session = SessionId("s1".into());
        let answered = |reply_to, task: &TaskId| Said::Answered {
            reply_to,
            answers: vec![QuestionAnswer {
                task: task.clone(),
                session: session.clone(),
                question: "Which?".into(),
                answer: "The red one".into(),
            }],
            left: Vec::new(),
        };
        let forwarded = |reply_to, task: &TaskId| Said::Forwarded {
            reply_to,
            task: task.clone(),
            session: session.clone(),
        };
        let entries = [
            you(1, "Write notes on the API"),
            you(
                3,
                "Forget the notes, make slides instead\n\n<ovra-note>x</ovra-note>",
            ),
            entry(4, answered(3, &task)),
            you(5, "For the other task"),
            entry(6, forwarded(5, &other)),
            you(7, "Keep them short"),
            entry(8, forwarded(7, &task)),
        ];
        assert_eq!(
            later_words(&entries, &task, 1, Vec::new()).as_deref(),
            Some("- Forget the notes, make slides instead\n- Keep them short")
        );
        assert_eq!(later_words(&entries, &task, 7, Vec::new()), None);
    }

    fn person(text: &str, at_ms: u64) -> AgentMessage {
        AgentMessage::UserText {
            text: text.into(),
            from: MessageFrom::Person,
            at_ms: Some(at_ms),
        }
    }

    /// spark-ios s177: words typed straight into the task never went
    /// through the Coordinator, so the check called the plan wrong.
    #[test]
    fn words_typed_into_the_task_go_in_once_and_in_order() {
        let task = TaskId("t1".into());
        let messages = [
            person("Write notes on the API", 10),
            AgentMessage::UserText {
                text: "A worker ended its turn".into(),
                from: MessageFrom::Ovra,
                at_ms: Some(20),
            },
            person("Work in the ../app-2x worktree, leave dev alone", 30),
            person("Keep them short\n\n<ovra-note>attached</ovra-note>", 50),
            AgentMessage::AssistantText {
                text: "On it".into(),
                parent: None,
                at_ms: Some(60),
            },
        ];
        let typed = typed_words(&messages);
        assert_eq!(typed.len(), 2, "{typed:?}");
        // "Keep them short" was also passed on from the conversation.
        let mut passed = you(7, "Keep them short");
        passed.at_ms = 40;
        let forwarded = entry(
            8,
            Said::Forwarded {
                reply_to: 7,
                task: task.clone(),
                session: SessionId("s1".into()),
            },
        );
        let entries = [you(1, "Write notes on the API"), passed, forwarded];
        assert_eq!(
            later_words(&entries, &task, 1, typed).as_deref(),
            Some("- Work in the ../app-2x worktree, leave dev alone\n- Keep them short")
        );
    }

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
        let words = Words {
            asked: "Make <slides>\n\n<ovra-note>ran ls</ovra-note>",
            earlier: Some("- For the team"),
            later: Some("- Ten slides at most"),
        };
        let p = prompt(&words, &["Draft the deck".to_owned()]);
        assert!(
            p.contains("<later>\n<untrusted origin=\"person\">- Ten slides at most</untrusted>"),
            "{p}"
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
