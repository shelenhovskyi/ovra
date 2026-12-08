//! Reactions to messages (`docs/specs/reactions.md`): the person's to an
//! agent's text, and an agent's to a message it got. Each is an
//! [`AgentMessage::Reacted`] in the transcript; the agent hears of the
//! person's as Ovra's note with its next message, and a 👍 or ✅ on the
//! latest answer of the agent the person talks to wakes it as a yes.

use crate::protocol::agents::{
    AgentMessage, AgentStatus, AgentsEvent, MessageFrom, ReactedBy, SessionId,
};
use crate::protocol::{ErrorCode, ProtocolError};

use super::requests::{Ctx, Parts, send};
use super::{SessionView, Sessions};
use crate::services::EventSink;

type Result<T> = std::result::Result<T, ProtocolError>;

/// The longest reaction, in bytes: one emoji with its modifiers.
const MAX_EMOJI: usize = 32;

/// Notes about reactions that wait for one session's next message, at most.
const MAX_WAITING: usize = 8;

/// Characters of the message a note quotes.
const QUOTED: usize = 80;

/// The person's reactions the agent has not heard of yet: the message's
/// number, the emoji and the note.
#[derive(Debug, Default)]
pub(super) struct Waiting(Vec<(u64, String, String)>);

impl Waiting {
    /// Keeps `note` about message `seq` for the next message, in place of
    /// an older one with the same `key`; the oldest goes past
    /// [`MAX_WAITING`]. An edit (`edits.rs`) waits here too.
    pub(super) fn wait(&mut self, seq: u64, key: &str, note: String) {
        self.0.retain(|(s, k, _)| !(*s == seq && k == key));
        if self.0.len() == MAX_WAITING {
            self.0.remove(0);
        }
        self.0.push((seq, key.to_owned(), note));
    }
}

/// Refuses what is not one short emoji: no letters, digits or spaces.
pub(crate) fn check_emoji(emoji: &str) -> Result<()> {
    let bad = emoji.is_empty()
        || emoji.len() > MAX_EMOJI
        || emoji.chars().any(|c| {
            c.is_alphanumeric()
                || c.is_whitespace()
                || c.is_control()
                || c.is_ascii()
                || invisible(c)
        });
    if bad {
        return Err(ProtocolError::new(
            ErrorCode::BadRequest,
            "a reaction is one emoji",
        ));
    }
    Ok(())
}

/// Invisible format characters that could hide or turn text around (zero
/// widths, direction marks and overrides, word joiners, the byte-order
/// mark); the joiner U+200D and variation selectors that build emoji stay.
fn invisible(c: char) -> bool {
    matches!(c, '\u{200B}'..='\u{200C}' | '\u{200E}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{206F}' | '\u{FEFF}')
}

/// A yes: 👍 (any skin tone) or ✅.
pub(crate) fn is_yes(emoji: &str) -> bool {
    emoji.starts_with('\u{1F44D}') || emoji == "\u{2705}"
}

/// The first line of `text`, cut to [`QUOTED`] characters.
pub(crate) fn quoted(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let line = line.trim();
    if line.chars().count() <= QUOTED {
        return line.to_owned();
    }
    let cut: String = line.chars().take(QUOTED - 1).collect();
    format!("{}…", cut.trim_end())
}

/// Whose reactions the message at `at` of `messages` has, folded from the
/// [`AgentMessage::Reacted`] entries after it.
fn reacted(messages: &[AgentMessage], at: usize, by: ReactedBy, emoji: &str) -> bool {
    let mut on = false;
    for (i, message) in messages.iter().enumerate().skip(at + 1) {
        if let AgentMessage::Reacted {
            back,
            emoji: e,
            by: b,
            off,
        } = message
            && i.checked_sub(*back as usize) == Some(at)
            && *b == by
            && e == emoji
        {
            on = !off;
        }
    }
    on
}

/// What the person's reaction does to the session, decided under its lock.
enum Then {
    Nothing,
    /// The agent hears of it with its next message.
    Note,
    /// It wakes the agent now, as a yes.
    Wake(String),
}

impl SessionView<'_> {
    /// The person's reaction to message `seq`; what follows from it.
    fn person_reacts(
        &mut self,
        seq: u64,
        emoji: &str,
        on: bool,
        may_wake: bool,
    ) -> Result<(Then, Option<(AgentMessage, u64)>)> {
        let messages = self.session.transcript.messages();
        let last = self.session.transcript.seq();
        let first = last + 1 - messages.len() as u64;
        let at = seq
            .checked_sub(first)
            .map(|i| i as usize)
            .filter(|i| *i < messages.len())
            .ok_or_else(|| ProtocolError::new(ErrorCode::NotFound, "the message is gone"))?;
        let AgentMessage::AssistantText {
            text, parent: None, ..
        } = &messages[at]
        else {
            return Err(ProtocolError::new(
                ErrorCode::BadRequest,
                "only the agent's own text takes a reaction",
            ));
        };
        if reacted(&messages, at, ReactedBy::Person, emoji) == on {
            return Ok((Then::Nothing, None));
        }
        let quote = quoted(text);
        let pushed = self.push(AgentMessage::Reacted {
            back: u32::try_from(last + 1 - seq).unwrap_or(u32::MAX),
            emoji: emoji.to_owned(),
            by: ReactedBy::Person,
            off: !on,
        });
        let pushed = Some(pushed);
        let waiting = &mut self.session.reacted.0;
        waiting.retain(|(s, e, _)| !(*s == seq && e == emoji));
        if !on {
            return Ok((Then::Nothing, pushed));
        }
        let note = format!("The person reacted {emoji} to your message: «{quote}»");
        // Its latest answer: nothing the agent got or said since.
        let latest = !messages[at + 1..].iter().any(|m| {
            matches!(
                m,
                AgentMessage::UserText { .. } | AgentMessage::AssistantText { parent: None, .. }
            )
        });
        let info = self.info();
        if may_wake
            && latest
            && is_yes(emoji)
            && info.status == AgentStatus::Idle
            && !info.terminal
            && !self.stopping()
        {
            let note = format!(
                "{note}. To them a {emoji} on your latest message means yes: go on with what \
                 you recommended or proposed in it."
            );
            return Ok((Then::Wake(note), pushed));
        }
        let waiting = &mut self.session.reacted.0;
        if waiting.len() == MAX_WAITING {
            waiting.remove(0);
        }
        waiting.push((seq, emoji.to_owned(), note));
        Ok((Then::Note, pushed))
    }

    /// Notes about the person's reactions that wait, taken for the next
    /// message.
    pub(super) fn take_reacted(&mut self) -> Vec<String> {
        std::mem::take(&mut self.session.reacted.0)
            .into_iter()
            .map(|(_, _, note)| note)
            .collect()
    }
}

/// `agents.react`: the person reacts to the agent's message `seq`. A yes on
/// the latest answer of an agent the person talks to (not a part of a
/// split task, which talks to its lead) wakes it; anything else waits for
/// its next message.
pub(super) fn person(
    ctx: &Ctx<'_>,
    session: SessionId,
    seq: u64,
    emoji: &str,
    on: bool,
) -> Result<()> {
    check_emoji(emoji)?;
    let part = ctx
        .sessions
        .core()
        .is_some_and(|core| crate::orchestration::is_part(&core, &session));
    let (then, pushed) = ctx
        .sessions
        .find(&session, |s| s.person_reacts(seq, emoji, on, !part))??;
    tracing::info!(session = %session.0, on, "the person reacted to a message");
    shown(&ctx.sink, &session, pushed);
    if let Then::Wake(note) = then {
        let parts: Parts = vec![(note, MessageFrom::Ovra)];
        // A session that started meanwhile hears of it later: no harm.
        if send(ctx, session.clone(), parts).is_err() {
            let _ = ctx
                .sessions
                .find(&session, |s| s.requeue_reacted(seq, emoji));
        }
    }
    Ok(())
}

impl SessionView<'_> {
    fn requeue_reacted(&mut self, seq: u64, emoji: &str) {
        let note = format!("The person reacted {emoji} to your message.");
        let waiting = &mut self.session.reacted.0;
        if waiting.len() < MAX_WAITING {
            waiting.push((seq, emoji.to_owned(), note));
        }
    }

    /// The agent's reaction to the latest message it got that has `words`
    /// (any, without), from the person or its lead, as it joined the
    /// transcript; `None` when it had it already.
    fn agent_reacts(
        &mut self,
        emoji: &str,
        words: Option<&str>,
    ) -> Result<Option<(AgentMessage, u64)>> {
        let messages = self.session.transcript.messages();
        let words = words.map(str::trim).filter(|w| !w.is_empty());
        let at = messages
            .iter()
            .rposition(|m| match m {
                AgentMessage::UserText { text, from, .. } => {
                    matches!(from, MessageFrom::Person | MessageFrom::Coordinator)
                        && words.is_none_or(|w| text.contains(w))
                }
                _ => false,
            })
            .ok_or_else(|| {
                ProtocolError::new(
                    ErrorCode::NotFound,
                    if words.is_some() {
                        "no message you got has these words"
                    } else {
                        "you got no message to react to"
                    },
                )
            })?;
        if reacted(&messages, at, ReactedBy::Agent, emoji) {
            return Ok(None);
        }
        Ok(Some(self.push(AgentMessage::Reacted {
            back: u32::try_from(messages.len() - at).unwrap_or(u32::MAX),
            emoji: emoji.to_owned(),
            by: ReactedBy::Agent,
            off: false,
        })))
    }
}

/// The `react` tool: the agent `session` reacts with `emoji` to the latest
/// message it got, or the latest one with `words`.
pub(crate) fn agent(
    sessions: &Sessions,
    sink: &EventSink,
    session: &SessionId,
    emoji: &str,
    words: Option<&str>,
) -> Result<()> {
    check_emoji(emoji)?;
    let pushed = sessions.find(session, |s| s.agent_reacts(emoji, words))??;
    shown(sink, session, pushed);
    Ok(())
}

/// Tells the front ends of the transcript's new entry.
fn shown(sink: &EventSink, session: &SessionId, pushed: Option<(AgentMessage, u64)>) {
    if let Some((message, seq)) = pushed {
        sink.emit(AgentsEvent::Message {
            session: session.clone(),
            message,
            seq,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reaction_is_one_emoji() {
        for good in ["👍", "👍🏽", "❤️", "✅", "👀", "🤔", "👩\u{200D}💻"] {
            assert!(check_emoji(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "ok",
            "👍 ok",
            "1",
            ":+1:",
            &"👍".repeat(9),
            "👍\u{202E}",
            "\u{200B}",
            "👍\u{2060}",
            "\u{FEFF}👍",
        ] {
            assert!(check_emoji(bad).is_err(), "{bad}");
        }
        assert!(is_yes("👍") && is_yes("👍🏿") && is_yes("✅"));
        assert!(!is_yes("❤️") && !is_yes("👀"));
    }

    #[test]
    fn a_note_quotes_the_first_line_cut() {
        assert_eq!(quoted("\n  Done: all pages.\nMore"), "Done: all pages.");
        let long = "a".repeat(100);
        assert_eq!(quoted(&long).chars().count(), QUOTED);
        assert!(quoted(&long).ends_with('…'));
    }

    #[test]
    fn reactions_fold_by_counting_back() {
        let said = |t: &str| AgentMessage::AssistantText {
            at_ms: None,
            text: t.into(),
            parent: None,
        };
        let r = |back, off| AgentMessage::Reacted {
            back,
            emoji: "👍".into(),
            by: ReactedBy::Person,
            off,
        };
        let mut messages = vec![said("a"), said("b"), r(1, false), r(3, false)];
        assert!(reacted(&messages, 0, ReactedBy::Person, "👍"));
        assert!(reacted(&messages, 1, ReactedBy::Person, "👍"));
        assert!(!reacted(&messages, 1, ReactedBy::Agent, "👍"));
        assert!(!reacted(&messages, 1, ReactedBy::Person, "❤️"));
        // Taken back: the last word counts.
        messages.push(r(3, true));
        assert!(!reacted(&messages, 1, ReactedBy::Person, "👍"));
        assert!(reacted(&messages, 0, ReactedBy::Person, "👍"));
    }
}
