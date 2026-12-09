//! Messages the person queues while a turn runs (`agents.queue`,
//! `docs/specs/plan-first.md`): each goes as the next message once a turn
//! ends, instead of interrupting the agent.

use crate::orchestration::Written;
use crate::protocol::agents::{
    AgentStatus, AgentsEvent, MAX_QUEUED, MessageFrom, QueuedMessage, SessionId,
};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::AgentImage;

use super::requests::{Ctx, Parts};
use super::{AgentHost, SessionView};

/// One session's queue.
#[derive(Debug, Default)]
pub(super) struct Later {
    /// The last id given out.
    made: u32,
    messages: Vec<Waiting>,
}

/// A queued message, with the context the person added to it, as it was
/// when they queued it.
#[derive(Debug)]
struct Waiting {
    id: u32,
    parts: Parts,
    images: Vec<AgentImage>,
    /// When and where the person wrote it.
    written: Written,
}

impl Later {
    /// What clients see.
    pub(super) fn is_empty(&self) -> bool {
        self.messages.is_empty()
    }

    pub(super) fn shown(&self) -> Vec<QueuedMessage> {
        self.messages
            .iter()
            .map(|m| QueuedMessage {
                id: m.id,
                // The sender's words, not Ovra's notes that went with them.
                text: m
                    .parts
                    .iter()
                    .find(|(_, from)| *from != MessageFrom::Ovra)
                    .or(m.parts.first())
                    .map(|(t, _)| t.clone())
                    .unwrap_or_default(),
            })
            .collect()
    }
}

impl SessionView<'_> {
    /// Adds `parts` to the queue of a session whose turn runs or that
    /// waits to start; `Ok(false)` for an idle session, which takes them
    /// now.
    fn queue(
        &mut self,
        parts: &Parts,
        images: &[AgentImage],
        written: Written,
    ) -> Result<bool, ProtocolError> {
        let status = self.status().clone();
        if self.stopping() || status.is_ended() {
            return Err(conflict("the session has ended"));
        }
        if status == AgentStatus::Idle {
            return Ok(false);
        }
        let later = &mut self.session.later;
        if later.messages.len() >= MAX_QUEUED {
            return Err(conflict(&format!(
                "{MAX_QUEUED} messages already wait; remove one or wait for the agent"
            )));
        }
        later.made += 1;
        later.messages.push(Waiting {
            id: later.made,
            parts: parts.clone(),
            images: images.to_vec(),
            written,
        });
        Ok(true)
    }

    /// Keeps `parts` for the run a relaunch starts (`relaunch`), whatever
    /// the session's status meanwhile; `first`: before what already waits.
    pub(super) fn keep(
        &mut self,
        parts: Parts,
        images: Vec<AgentImage>,
        written: Written,
        first: bool,
    ) -> Result<u32, ProtocolError> {
        let later = &mut self.session.later;
        if later.messages.len() >= MAX_QUEUED {
            return Err(conflict(&format!(
                "{MAX_QUEUED} messages already wait; remove one or wait for the agent"
            )));
        }
        later.made += 1;
        let waiting = Waiting {
            id: later.made,
            parts,
            images,
            written,
        };
        if first {
            later.messages.insert(0, waiting);
        } else {
            later.messages.push(waiting);
        }
        Ok(later.made)
    }

    pub(super) fn unqueue(&mut self, id: u32) -> bool {
        let messages = &mut self.session.later.messages;
        let before = messages.len();
        messages.retain(|m| m.id != id);
        messages.len() != before
    }

    /// The oldest message, once its session is idle and not stopping.
    fn next_queued(&mut self) -> Option<(Parts, Vec<AgentImage>, Written)> {
        if self.stopping() || *self.status() != AgentStatus::Idle {
            return None;
        }
        let messages = &mut self.session.later.messages;
        (!messages.is_empty()).then(|| {
            let first = messages.remove(0);
            (first.parts, first.images, first.written)
        })
    }

    /// An ended session takes no more messages.
    pub(super) fn drop_queue(&mut self) -> bool {
        let had = !self.session.later.messages.is_empty();
        self.session.later.messages.clear();
        had
    }
}

/// `agents.queue`: `parts`, `written` by the person, wait for the running
/// turn, or go now to an idle session.
pub(super) fn queue(
    ctx: &Ctx<'_>,
    session: &SessionId,
    parts: Parts,
    images: Vec<AgentImage>,
    written: Written,
) -> Result<(), ProtocolError> {
    super::requests::check_parts(&parts)?;
    let queued = ctx
        .sessions
        .find(session, |s| s.queue(&parts, &images, written))??;
    if queued {
        changed(ctx, session);
        Ok(())
    } else {
        let mut parts = parts;
        let commands = super::requests::with_commands(ctx, session, &mut parts);
        let sent = super::requests::send_parts(ctx, session.clone(), parts, images, written);
        super::requests::commands_settled(ctx, session, &commands, sent.is_ok());
        sent
    }
}

/// `agents.unqueue`.
pub(super) fn unqueue(ctx: &Ctx<'_>, session: &SessionId, id: u32) -> Result<(), ProtocolError> {
    if !ctx.sessions.find(session, |s| s.unqueue(id))? {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            "the message was already sent",
        ));
    }
    changed(ctx, session);
    Ok(())
}

/// Tells clients the session's queue.
pub(super) fn changed(ctx: &Ctx<'_>, session: &SessionId) {
    if let Ok(queue) = ctx.sessions.find(session, |s| s.session.later.shown()) {
        ctx.sink.emit(AgentsEvent::Queue {
            session: session.clone(),
            queue,
        });
    }
}

impl AgentHost {
    /// A turn ended: the oldest queued message, if any, starts the next.
    pub(super) fn send_queued(&self) {
        let Some(core) = self.sessions.core() else {
            return;
        };
        let ctx = core.agents_ctx();
        let Ok(Some((mut parts, images, written))) =
            self.sessions.find(&self.session, |s| s.next_queued())
        else {
            return;
        };
        changed(&ctx, &self.session);
        // The person's commands' output goes with the message now.
        let commands = super::requests::with_commands(&ctx, &self.session, &mut parts);
        // Checked when queued; a session that ended meanwhile refuses, and
        // the transcript says what did not go.
        let sent =
            super::requests::send_parts(&ctx, self.session.clone(), parts.clone(), images, written);
        super::requests::commands_settled(&ctx, &self.session, &commands, sent.is_ok());
        if let Err(err) = sent {
            let text = parts.first().map(|(t, _)| t.as_str()).unwrap_or_default();
            let line: String = text.lines().next().unwrap_or("").chars().take(80).collect();
            self.message(crate::protocol::agents::AgentMessage::Error {
                message: format!("A queued message was not sent ({}): {line}", err.message),
            });
        }
    }

    /// The session ended: what waited for it is dropped.
    pub(super) fn drop_queue(&self) {
        if self.sessions.find(&self.session, |s| s.drop_queue()) == Ok(true) {
            self.sink.emit(AgentsEvent::Queue {
                session: self.session.clone(),
                queue: Vec::new(),
            });
        }
    }
}

fn conflict(message: &str) -> ProtocolError {
    ProtocolError::new(ErrorCode::Conflict, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_queue_shows_the_senders_words_not_ovras_notes() {
        let waiting = |parts: Parts| Waiting {
            id: 1,
            parts,
            images: Vec::new(),
            written: Written::now(false),
        };
        let mut later = Later::default();
        later.messages.push(waiting(vec![
            ("Ovra's note".into(), MessageFrom::Ovra),
            ("hi".into(), MessageFrom::Person),
        ]));
        later
            .messages
            .push(waiting(vec![("only a note".into(), MessageFrom::Ovra)]));
        let shown: Vec<_> = later.shown().into_iter().map(|m| m.text).collect();
        assert_eq!(shown, ["hi", "only a note"]);
    }
}
