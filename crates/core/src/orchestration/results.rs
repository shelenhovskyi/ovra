//! What the project's agents found and said, for the Coordinator's answer
//! facts: each agent's words in its latest turn, the summary it asked for
//! review with, and the latest entries of each task's board. Read only and
//! cut to budgets, so the Coordinator can summarize a part's result instead
//! of sending the person to open it, without whole transcripts in its prompt.

use super::tasks;
use crate::Core;
use crate::protocol::agents::{AgentMessage, SessionId};
use crate::protocol::board::{Author, EntryBody, Recipient};
use crate::protocol::projects::ProjectId;
use crate::untrusted::untrusted;

/// Most characters of one agent's words.
const PER_AGENT: usize = 4_000;
/// Most characters of all agents' words together; the newest agents come
/// first, so older ones are left out when it runs out.
const ALL_AGENTS: usize = 24_000;
/// Less than this left of [`ALL_AGENTS`] is not worth a line.
const MIN_LEFT: usize = 200;
/// Most characters of the summary an agent asked for review with.
const SUMMARY: usize = 1_000;
/// The latest entries of each board, and most characters of one.
const BOARD_ENTRIES: usize = 10;
const BOARD_ENTRY: usize = 300;
/// Most boards, newest tasks first.
const BOARDS: usize = 5;

/// The words of `agents` (each with its `A<n>` label), newest first.
pub(super) fn said(core: &Core, agents: &[(usize, SessionId)]) -> String {
    let mut out = String::new();
    let mut left = ALL_AGENTS;
    for (label, session) in agents.iter().rev() {
        if left < MIN_LEFT {
            break;
        }
        let words = turn_words(core, session);
        let summary = super::review::of_session(core, session)
            .and_then(|r| r.summary)
            .filter(|s| !s.trim().is_empty());
        if words.is_none() && summary.is_none() {
            continue;
        }
        let mut line = format!("- A{label}:");
        if let Some(summary) = summary {
            let summary = cut(&summary, SUMMARY.min(left));
            left = left.saturating_sub(summary.chars().count());
            line.push_str(&format!(
                " asked for review with {}",
                untrusted("agent", &summary)
            ));
        }
        if let Some(words) = words.filter(|_| left >= MIN_LEFT) {
            let words = cut(&words, PER_AGENT.min(left));
            left = left.saturating_sub(words.chars().count());
            line.push_str(&format!(" said {}", untrusted("agent", &words)));
        }
        out.push_str(&line);
        out.push('\n');
    }
    if out.is_empty() {
        return out;
    }
    format!("What the agents said in their latest turn, newest first (cut when long):\n{out}")
}

/// Everything the agent wrote to the person in its latest turn, in order,
/// without tool calls or what its subagents wrote.
pub(super) fn turn_words(core: &Core, session: &SessionId) -> Option<String> {
    let transcript = core.sessions().find(session, |s| s.transcript()).ok()?;
    let mut texts: Vec<&str> = transcript
        .iter()
        .rev()
        .take_while(|m| !matches!(m, AgentMessage::UserText { .. }))
        .filter_map(|m| match m {
            AgentMessage::AssistantText {
                text, parent: None, ..
            } if !text.trim().is_empty() => Some(text.trim()),
            _ => None,
        })
        .collect();
    texts.reverse();
    (!texts.is_empty()).then(|| texts.join("\n\n"))
}

/// The latest entries of the boards of the project's latest tasks.
pub(super) fn boards(core: &Core, project: &ProjectId) -> String {
    let found: Vec<(tasks::Entry, Vec<crate::protocol::board::BoardEntry>)> = {
        let state = core.orchestration_state();
        let state = state.lock();
        state
            .tasks
            .iter()
            .rev()
            .filter(|t| &t.project == project)
            .filter_map(|t| {
                let entries = &state.boards.get(&t.id)?.entries;
                let latest = entries[entries.len().saturating_sub(BOARD_ENTRIES)..].to_vec();
                (!latest.is_empty()).then(|| (t.clone(), latest))
            })
            .take(BOARDS)
            .collect()
    };
    let mut out = String::new();
    for (task, entries) in found.into_iter().rev() {
        let title = core
            .sessions()
            .find(&task.coordinator, |s| s.info().title)
            .unwrap_or_default();
        out.push_str(&format!(
            "Board of task {}, latest entries:\n",
            untrusted("agent", &title)
        ));
        for entry in entries {
            out.push_str(&format!(
                "- {} {}\n",
                author(&entry.author),
                body(&entry.body)
            ));
        }
    }
    out
}

fn author(author: &Author) -> String {
    match author {
        Author::Person => "the person".to_owned(),
        Author::Coordinator => "the task's lead".to_owned(),
        Author::Worker { name } => format!("part {}", untrusted("agent", name)),
        Author::Ovra => "Ovra".to_owned(),
    }
}

fn body(body: &EntryBody) -> String {
    let text = |t: &str| untrusted("agent", &cut(t, BOARD_ENTRY));
    match body {
        EntryBody::Claim { paths, note, .. } => {
            let note = if note.trim().is_empty() {
                String::new()
            } else {
                format!(": {}", text(note))
            };
            format!("claims {}{note}", text(&paths.join(", ")))
        }
        EntryBody::Release { paths, .. } => format!("gives back {}", text(&paths.join(", "))),
        EntryBody::Question {
            to, text: asked, ..
        } => {
            let to = match to {
                Recipient::Person => "the person".to_owned(),
                Recipient::Coordinator => "the lead".to_owned(),
                Recipient::Worker { name } => format!("part {}", untrusted("agent", name)),
            };
            format!("asks {to}: {}", text(asked))
        }
        EntryBody::Answer { text: said, .. } => format!("answers: {}", text(said)),
        EntryBody::Note { text: said } => format!("notes: {}", text(said)),
        EntryBody::Ovra { text: said } => format!("(Ovra) {}", text(said)),
    }
}

/// `text` within `max` characters: its start and its end, with what was
/// cut in between said in a line.
pub(super) fn cut(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let note = format!("\n[{} characters cut]\n", count.saturating_sub(max));
    let keep = max.saturating_sub(note.chars().count());
    let head = keep * 2 / 3;
    let tail = keep - head;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}{note}{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_text_keeps_its_start_and_end_within_the_budget() {
        let text = format!("{}{}", "a".repeat(5_000), "z".repeat(5_000));
        let short = cut(&text, 1_000);
        assert!(short.chars().count() <= 1_000);
        assert!(short.starts_with("aaa") && short.ends_with("zzz"));
        assert!(short.contains("[9000 characters cut]"));
        assert_eq!(cut("short", 1_000), "short");
    }
}
