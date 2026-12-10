//! Going back to an earlier turn sets back the agent's conversation too
//! (`docs/specs/rewind.md`). Nothing is kept for it but the transcript:
//! each turn's end says where the conversation stood ([`AgentMessage::TurnEnd`]'s
//! `point`), and a go-back says where the next run continues from
//! ([`AgentMessage::WentBack`]).

use super::AgentHost;
use super::requests::{Ctx, leading_part, title};
use crate::Core;
use crate::orchestration::copy_turns;
use crate::protocol::agents::SessionMode;
use crate::protocol::agents::{AgentMessage, AgentStatus, Checkpoint, ResumePoint, SessionId};
use crate::protocol::{ErrorCode, ProtocolError};
use crate::services::{Result, ToolRole};

/// The most turns listed to go back to.
const LISTED: usize = 100;

/// What a go-back sets back besides the conversation.
enum Files {
    /// The person's folder, as `docs/specs/checkpoints.md` says.
    Direct,
    /// The session's own copy, whole.
    Copy(Core),
    /// Nothing: a research session changes no files.
    None,
}

/// Refuses a session the person does not talk to: a task's lead, a part.
fn files(ctx: &Ctx<'_>, session: &SessionId) -> Result<Files> {
    let (mode, launch) = ctx
        .sessions
        .find(session, |s| (s.info().mode, s.launch()))?;
    let refused = |why: &str| Err(ProtocolError::new(ErrorCode::BadRequest, why));
    if launch.and_then(|l| l.tools) == Some(ToolRole::Coordinator) {
        return refused("a task's lead keeps no earlier turns to go back to");
    }
    match mode {
        SessionMode::Direct => Ok(Files::Direct),
        SessionMode::Research => Ok(Files::None),
        SessionMode::Isolated if leading_part(ctx, session).is_some() => {
            refused("a part of a task goes back only with its lead")
        }
        SessionMode::Isolated => ctx
            .sessions
            .core()
            .map(Files::Copy)
            .ok_or_else(|| ProtocolError::new(ErrorCode::Unavailable, "Ovra is shutting down")),
    }
}

/// `agents.checkpoints`: the turns of `session` that can be gone back to,
/// newest first.
pub(super) async fn checkpoints(ctx: &Ctx<'_>, session: &SessionId) -> Result<Vec<Checkpoint>> {
    let copy = match files(ctx, session)? {
        Files::Direct => return ctx.sessions.direct.checkpoints(session).await,
        Files::Copy(core) => Some(copy_turns::turns(&core, session)),
        Files::None => None,
    };
    let all = ctx.sessions.find(session, |s| s.whole_transcript())?;
    // The conversation goes back with the files: only where it is known.
    let mut list: Vec<Checkpoint> = heads(&all)
        .into_iter()
        .filter(|c| copy.as_ref().is_none_or(|turns| turns.contains(&c.turn)))
        .filter(|c| before(&all, c.turn).is_some())
        .collect();
    list.reverse();
    list.truncate(LISTED);
    Ok(list)
}

/// Each turn's first message, as a checkpoint whose files are not counted.
fn heads(all: &[AgentMessage]) -> Vec<Checkpoint> {
    let mut heads = Vec::new();
    let mut previous: Option<&AgentMessage> = None;
    for message in all {
        if let AgentMessage::UserText { text, at_ms, .. } = message
            && !matches!(previous, Some(AgentMessage::UserText { .. }))
        {
            heads.push(Checkpoint {
                turn: u32::try_from(heads.len() + 1).unwrap_or(u32::MAX),
                at_ms: at_ms.unwrap_or(0),
                message: title(text),
                files_changed: 0,
            });
        }
        previous = Some(message);
    }
    heads
}

/// `agents.go_back`: sets the files back to before `turn` and marks where
/// the conversation goes on from. Answers the files set back, those kept
/// and whether it can be undone.
pub(super) async fn go_back(
    ctx: &Ctx<'_>,
    session: &SessionId,
    turn: u32,
) -> Result<(Vec<String>, Vec<String>, bool)> {
    let files = files(ctx, session)?;
    let (all, status, project) = ctx.sessions.find(session, |s| {
        (s.whole_transcript(), s.status().clone(), s.info().project)
    })?;
    let busy = status != AgentStatus::Idle && !status.is_ended();
    if turn == 0 || heads(&all).len() < turn as usize {
        return Err(ProtocolError::new(
            ErrorCode::NotFound,
            format!("the session has no turn {turn}"),
        ));
    }
    let point = before(&all, turn);
    let kept = point.is_none();
    let direct = &ctx.sessions.direct;
    let (restored, conflicts, can_undo) = match files {
        Files::Direct => {
            let (restored, conflicts) = direct.go_back(session, turn).await?;
            if !kept {
                // The conversation is back there too: nothing to tell.
                direct.forget_note(session);
            }
            let can_undo = !kept || !restored.is_empty();
            (restored, conflicts, can_undo)
        }
        // Direct mode refuses a running turn itself, after what it lacks.
        _ if busy => {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "the agent is working on a turn; stop it first",
            ));
        }
        // A copy has no note to tell the agent its files went back.
        _ if kept => {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "this agent's conversation cannot be set back",
            ));
        }
        Files::Copy(core) => (
            copy_turns::go_back(&core, session, turn).await?,
            Vec::new(),
            true,
        ),
        Files::None => (Vec::new(), Vec::new(), true),
    };
    if can_undo {
        let host = AgentHost::new(
            session.clone(),
            project,
            ctx.sessions.clone(),
            ctx.sink.clone(),
        );
        host.message(AgentMessage::WentBack {
            turn,
            point: point.flatten(),
            kept,
        });
        ctx.sessions.find(session, |s| {
            s.went_back(Some(turn), true);
            // A running process holds the later turns: the next message
            // starts it again.
            if !kept && s.process().is_some() {
                s.relaunch().set_rewind(true);
            }
        })?;
    }
    Ok((restored, conflicts, can_undo))
}

/// `agents.undo_go_back`: puts back the files and the conversation the
/// last go-back set back. Answers the files put back and those kept.
pub(super) async fn undo(ctx: &Ctx<'_>, session: &SessionId) -> Result<(Vec<String>, Vec<String>)> {
    let files = files(ctx, session)?;
    let (can, project) = ctx
        .sessions
        .find(session, |s| (s.info().can_undo_go_back, s.info().project))?;
    let direct = &ctx.sessions.direct;
    let (restored, kept) = match files {
        // Direct mode says itself why it cannot.
        Files::Direct if !can || direct.can_undo_go_back(session) => {
            direct.undo_go_back(session).await?
        }
        _ if !can => {
            return Err(ProtocolError::new(
                ErrorCode::Conflict,
                "there is no go-back to undo",
            ));
        }
        Files::Copy(core) => (copy_turns::undo(&core, session).await?, Vec::new()),
        Files::Direct | Files::None => (Vec::new(), Vec::new()),
    };
    let host = AgentHost::new(
        session.clone(),
        project,
        ctx.sessions.clone(),
        ctx.sink.clone(),
    );
    host.message(AgentMessage::WentBackUndone);
    ctx.sessions.find(session, |s| {
        s.went_back(None, false);
        s.relaunch().set_rewind(false);
    })?;
    Ok((restored, kept))
}

/// Where the conversation stood when turn `turn` (from 1) started, over the
/// whole transcript `all`: `Some(None)` for a new conversation (turn 1, or
/// a go-back to it), `None` when it is not known (a turn ended without a
/// point: an agent that reports none, a transcript saved before).
pub(crate) fn before(all: &[AgentMessage], turn: u32) -> Option<Option<ResumePoint>> {
    // `None`: not known; `Some(None)`: a new conversation.
    let mut now: Option<Option<ResumePoint>> = Some(None);
    // What each go-back replaced, for its undo.
    let mut undo = Vec::new();
    let mut turns = 0;
    // Whether the turn before said where it left the conversation: one cut
    // off without its end did not.
    let mut settled = true;
    let mut previous: Option<&AgentMessage> = None;
    for message in all {
        if matches!(message, AgentMessage::UserText { .. })
            && !matches!(previous, Some(AgentMessage::UserText { .. }))
        {
            turns += 1;
            if !std::mem::replace(&mut settled, false) {
                now = None;
            }
            if turns == turn {
                return now;
            }
        }
        if matches!(
            message,
            AgentMessage::TurnEnd { .. }
                | AgentMessage::Cleared
                | AgentMessage::WentBack { .. }
                | AgentMessage::WentBackUndone
        ) {
            settled = true;
        }
        match message {
            AgentMessage::TurnEnd { point, .. } => now = point.clone().map(Some),
            AgentMessage::Cleared => now = None,
            AgentMessage::WentBack { point, kept, .. } => {
                let to = if *kept {
                    now.clone()
                } else {
                    Some(point.clone())
                };
                undo.push(std::mem::replace(&mut now, to));
            }
            AgentMessage::WentBackUndone => {
                if let Some(was) = undo.pop() {
                    now = was;
                }
            }
            _ => {}
        }
        previous = Some(message);
    }
    None
}

/// Where the next run continues the conversation from, when a go-back is
/// the last word of the transcript's end `messages` (no run started or
/// turn ended after it, and it was not undone): `Some(None)` for a new
/// conversation.
pub(crate) fn pending(messages: &[AgentMessage]) -> Option<Option<ResumePoint>> {
    for message in messages.iter().rev() {
        match message {
            AgentMessage::WentBack {
                point, kept: false, ..
            } => return Some(point.clone()),
            AgentMessage::WentBack { .. }
            | AgentMessage::WentBackUndone
            | AgentMessage::TurnEnd { .. }
            | AgentMessage::Started { .. } => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::agents::{MessageFrom, TurnUsage};

    fn said() -> AgentMessage {
        AgentMessage::UserText {
            text: "do".into(),
            from: MessageFrom::Person,
            at_ms: None,
        }
    }

    fn said_by_ovra() -> AgentMessage {
        AgentMessage::UserText {
            text: "note".into(),
            from: MessageFrom::Ovra,
            at_ms: None,
        }
    }

    fn end(at: Option<&str>) -> AgentMessage {
        AgentMessage::TurnEnd {
            usage: TurnUsage::default(),
            point: at.map(|m| point("c", m)),
        }
    }

    fn point(conversation: &str, message: &str) -> ResumePoint {
        ResumePoint {
            conversation: conversation.into(),
            message: message.into(),
        }
    }

    fn back(turn: u32, at: Option<ResumePoint>) -> AgentMessage {
        AgentMessage::WentBack {
            turn,
            point: at,
            kept: false,
        }
    }

    #[test]
    fn a_turn_starts_where_the_one_before_ended() {
        let all = [said(), end(Some("m1")), said(), end(Some("m2")), said()];
        assert_eq!(before(&all, 1), Some(None));
        assert_eq!(before(&all, 2), Some(Some(point("c", "m1"))));
        assert_eq!(before(&all, 3), Some(Some(point("c", "m2"))));
        // Not started yet.
        assert_eq!(before(&all, 4), None);
        // A turn that ended without a point: not known.
        let unknown = [said(), end(None), said()];
        assert_eq!(before(&unknown, 2), None);
        // Several messages in a row are one turn.
        let notes = [said(), end(Some("m1")), said(), said_by_ovra(), said()];
        assert_eq!(before(&notes, 2), Some(Some(point("c", "m1"))));
        // Nor is a turn cut off before its end.
        let cut = [
            said(),
            end(Some("m1")),
            said(),
            AgentMessage::Interrupted,
            said(),
        ];
        assert_eq!(before(&cut, 3), None);
    }

    #[test]
    fn a_turn_after_a_go_back_starts_where_the_go_back_went() {
        let m1 = point("c", "m1");
        let all = [
            said(),
            end(Some("m1")),
            said(),
            end(Some("m2")),
            back(2, Some(m1.clone())),
            said(),
            end(Some("m3")),
            said(),
        ];
        assert_eq!(before(&all, 3), Some(Some(m1)));
        assert_eq!(before(&all, 4), Some(Some(point("c", "m3"))));
        // Undone, the conversation is where it was.
        let undone = [
            said(),
            end(Some("m1")),
            back(1, None),
            AgentMessage::WentBackUndone,
            said(),
        ];
        assert_eq!(before(&undone, 2), Some(Some(point("c", "m1"))));
        // Gone back to the first turn: a new conversation.
        let anew = [said(), end(Some("m1")), back(1, None), said()];
        assert_eq!(before(&anew, 2), Some(None));
    }

    #[test]
    fn only_a_go_back_nothing_ran_after_waits_for_the_next_run() {
        let m1 = point("c", "m1");
        let waits = [said(), end(Some("m1")), back(2, Some(m1.clone())), said()];
        assert_eq!(pending(&waits), Some(Some(m1.clone())));
        assert_eq!(pending(&[said(), end(None), back(1, None)]), Some(None));
        let undone = [back(2, Some(m1.clone())), AgentMessage::WentBackUndone];
        assert_eq!(pending(&undone), None);
        let ran = [back(2, Some(m1)), said(), end(Some("m3"))];
        assert_eq!(pending(&ran), None);
        let kept = AgentMessage::WentBack {
            turn: 2,
            point: None,
            kept: true,
        };
        assert_eq!(pending(&[kept]), None);
        assert_eq!(pending(&[said(), end(Some("m1"))]), None);
    }
}
