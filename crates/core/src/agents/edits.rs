//! The person edits a message they sent (`docs/specs/edit-message.md`). The
//! edit is an [`AgentMessage::Edited`] in the transcript, which stays
//! append-only, and the agent gets a note with the new words: at once while
//! its process runs, else with its next message. The agent's own history
//! is never rewritten: the note says which words count.

use crate::protocol::agents::{AgentMessage, AgentsEvent, MessageFrom, SessionId};
use crate::protocol::{ErrorCode, ProtocolError};

use super::SessionView;
use super::reactions::quoted;
use super::requests::{Ctx, Parts, check_text, send};

type Result<T> = std::result::Result<T, ProtocolError>;

/// What an edit waits under among the notes for the next message.
const KEY: &str = "edit";

/// The note the agent gets about an edit of the message that said `old`.
fn note(old: &str, new: &str) -> String {
    format!(
        "The person edited their message «{}». It now reads:\n<edited>\n{new}\n</edited>\n\
         Take the new words as what they meant. If your answer or your work no longer \
         fits them, say what changes and go on from there.",
        quoted(old)
    )
}

impl SessionView<'_> {
    /// The person's edit of their message `seq` to `text`: the transcript's
    /// new entry and the note, or `None` when the words are the same.
    fn person_edits(
        &mut self,
        seq: u64,
        text: &str,
    ) -> Result<Option<((AgentMessage, u64), String)>> {
        let messages = self.session.transcript.messages();
        let last = self.session.transcript.seq();
        let first = last + 1 - messages.len() as u64;
        let at = seq
            .checked_sub(first)
            .map(|i| i as usize)
            .filter(|i| *i < messages.len())
            .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "the message is gone"))?;
        let AgentMessage::UserText {
            text: sent,
            from: MessageFrom::Person,
            ..
        } = &messages[at]
        else {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "only your own message can be edited",
            ));
        };
        // Its words now: the latest edit's, if any.
        let now = messages[at + 1..]
            .iter()
            .enumerate()
            .filter_map(|(i, m)| match m {
                AgentMessage::Edited { back, text }
                    if (at + 1 + i).checked_sub(*back as usize) == Some(at) =>
                {
                    Some(text)
                }
                _ => None,
            })
            .next_back()
            .unwrap_or(sent);
        if now.trim_end() == text.trim_end() {
            return Ok(None);
        }
        let note = note(now, text.trim_end());
        let pushed = self.push(AgentMessage::Edited {
            back: u32::try_from(last + 1 - seq).unwrap_or(u32::MAX),
            text: text.trim_end().to_owned(),
        });
        Ok(Some((pushed, note)))
    }
}

/// `agents.edit_sent`: the person edits their message `seq` of `session`.
/// The agent hears of it at once while its process runs (a new turn when
/// idle, after the current one when it works); a session without one, in
/// the terminal fallback or a part of a split task (which talks to its
/// lead, not the person) hears of it with its next message.
pub(super) fn person(ctx: &Ctx<'_>, session: SessionId, seq: u64, text: &str) -> Result<()> {
    check_text(text)?;
    let part = ctx
        .sessions
        .core()
        .is_some_and(|core| crate::orchestration::is_part(&core, &session));
    if part {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a task's agent takes messages from its lead, not edits",
        ));
    }
    let Some(((message, number), note)) = ctx
        .sessions
        .find(&session, |s| s.person_edits(seq, text))??
    else {
        return Ok(());
    };
    tracing::info!(session = %session.0, "the person edited a message");
    ctx.sink.emit(AgentsEvent::Message {
        session: session.clone(),
        message,
        seq: number,
    });
    let (runs, terminal) = ctx.sessions.find(&session, |s| {
        (s.process().is_some() && !s.stopping(), s.info().terminal)
    })?;
    let parts: Parts = vec![(note.clone(), MessageFrom::Ovra)];
    if !(runs && !terminal && send(ctx, session.clone(), parts).is_ok()) {
        ctx.sessions
            .find(&session, |s| s.session.reacted.wait(seq, KEY, note))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::note;

    #[test]
    fn the_note_quotes_the_old_first_line_and_gives_the_new_words_whole() {
        let said = note(
            "Fix the login\nand the logout",
            "Fix the logout only\nnot the login",
        );
        assert!(said.starts_with("The person edited their message «Fix the login»."));
        assert!(said.contains("<edited>\nFix the logout only\nnot the login\n</edited>"));
    }
}
