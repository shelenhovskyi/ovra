//! A session's transcript, kept within memory limits. The agent keeps its own
//! full history (Claude Code: its session file), and the store keeps every
//! message Ovra saw; in memory the core keeps only the end, which the turn
//! logic reads, and reads the rest from the store when asked
//! ([`super::Sessions::messages`]).

use std::collections::VecDeque;

use crate::protocol::agents::{AgentMessage, ToolCall, TurnUsage};

/// Messages a transcript shows at most (`agents.transcript`); older ones
/// stay in the store but are not read.
pub(crate) const MAX_MESSAGES: usize = 5_000;
/// Messages kept in memory at least, besides all of the latest turn's.
pub(crate) const KEPT: usize = 200;
/// Longest text kept in one message, and the longest prompt accepted.
pub(crate) const MAX_TEXT_BYTES: usize = 64 * 1024;

#[derive(Debug, Default)]
pub(crate) struct Transcript {
    /// The end of the transcript: at least the last [`KEPT`] messages and
    /// all of the latest turn's, at most [`MAX_MESSAGES`].
    messages: VecDeque<AgentMessage>,
    usage: TurnUsage,
    /// Messages to the agent so far: each run of user texts is one, and
    /// starts a turn (`Checkpoint::turn`).
    turns: u32,
    /// Whether [`Self::turns`] counted every turn: not after a restore that
    /// left older messages in the store, until they are counted
    /// ([`Self::count_turns`]).
    turns_known: bool,
    /// At least this many turns: the latest one numbered before (a
    /// checkpoint's) when restored.
    turns_at_least: u32,
    /// Messages added so far, also those only the store keeps: the number of
    /// the last one (`agents.message`'s `seq`).
    seq: u64,
    /// The number of the message that started the latest turn; 0 for none.
    turn_from: u64,
}

impl Transcript {
    pub(crate) fn new() -> Self {
        Self {
            turns_known: true,
            ..Self::default()
        }
    }

    /// Adds `message`, cut to the limits, and returns what was kept.
    pub(crate) fn push(&mut self, message: AgentMessage) -> AgentMessage {
        let message = clip(message);
        self.seq += 1;
        if starts_turn(self.messages.back(), &message) {
            self.turns += 1;
            self.turn_from = self.seq;
        }
        if let AgentMessage::TurnEnd { usage, .. } = &message {
            add(&mut self.usage, usage);
        }
        self.messages.push_back(message.clone());
        self.forget_old();
        message
    }

    /// Drops what memory need not keep: beyond [`KEPT`], what came before
    /// the latest turn, and beyond [`MAX_MESSAGES`] anything.
    fn forget_old(&mut self) {
        while self.messages.len() > MAX_MESSAGES
            || (self.messages.len() > KEPT && self.first_seq() < self.turn_from)
        {
            self.messages.pop_front();
        }
    }

    /// A transcript loaded from the store: its last messages, at least the
    /// latest turn's when there are older ones (`total` in all), with the
    /// usage summed when saved (older turns may no longer be among the
    /// messages). Turns count on from `at_least`, the latest one numbered
    /// before (a checkpoint's).
    pub(crate) fn restore(
        messages: Vec<AgentMessage>,
        total: u64,
        usage: TurnUsage,
        at_least: u32,
    ) -> Self {
        let total = total.max(messages.len() as u64);
        let first = total + 1 - messages.len() as u64;
        let mut previous = None;
        let mut turns = 0;
        let mut turn_from = 0;
        for (at, message) in (first..).zip(&messages) {
            if starts_turn(previous, message) {
                turns += 1;
                turn_from = at;
            }
            previous = Some(message);
        }
        let mut transcript = Self {
            seq: total,
            messages: messages.into(),
            usage,
            turns_known: first == 1,
            turns: turns.max(at_least),
            turns_at_least: at_least,
            turn_from,
        };
        transcript.forget_old();
        transcript
    }

    /// The number of the latest turn, from 1; 0 before the first message.
    /// Wrong after a restore until [`Self::count_turns`].
    pub(crate) fn turns(&self) -> u32 {
        self.turns
    }

    /// Whether [`Self::turns`] needs [`Self::count_turns`] first.
    pub(crate) fn turns_known(&self) -> bool {
        self.turns_known
    }

    /// Counts the turns over `all` the messages, the store's.
    pub(crate) fn count_turns<'a>(&mut self, all: impl IntoIterator<Item = &'a AgentMessage>) {
        let mut previous = None;
        let mut turns = 0;
        for message in all {
            turns += u32::from(starts_turn(previous, message));
            previous = Some(message);
        }
        self.turns = turns.max(self.turns_at_least).max(self.turns);
        self.turns_known = true;
    }

    /// The messages kept in memory, oldest first: the transcript's end.
    pub(crate) fn messages(&self) -> Vec<AgentMessage> {
        self.messages.iter().cloned().collect()
    }

    /// The messages kept in memory, oldest first.
    pub(crate) fn kept(&self) -> impl DoubleEndedIterator<Item = &AgentMessage> {
        self.messages.iter()
    }

    /// The number of the first message kept in memory; the ones before it
    /// are in the store.
    pub(crate) fn first_seq(&self) -> u64 {
        self.seq + 1 - self.messages.len() as u64
    }

    /// The number of the last message added; 0 before the first.
    pub(crate) fn seq(&self) -> u64 {
        self.seq
    }

    pub(crate) fn usage(&self) -> &TurnUsage {
        &self.usage
    }
}

/// `message` with the shared terms of its tool call, from `map(name, input)`
/// when it has none: a call saved before transcripts carried them loads as
/// `other`. Mapping a call that is `other` again changes nothing.
pub(crate) fn with_call(
    mut message: AgentMessage,
    map: impl FnOnce(&str, &serde_json::Value) -> ToolCall,
) -> AgentMessage {
    if let AgentMessage::ToolUse {
        name, input, call, ..
    } = &mut message
        && *call == ToolCall::default()
    {
        *call = map(name, input);
    }
    message
}

/// A user text after anything but another one: the next message to the
/// agent, whose parts (the person's text, Ovra's notes) come in a row.
fn starts_turn(previous: Option<&AgentMessage>, message: &AgentMessage) -> bool {
    matches!(message, AgentMessage::UserText { .. })
        && !matches!(previous, Some(AgentMessage::UserText { .. }))
}

fn add(total: &mut TurnUsage, turn: &TurnUsage) {
    total.input_tokens = total.input_tokens.saturating_add(turn.input_tokens);
    total.output_tokens = total.output_tokens.saturating_add(turn.output_tokens);
    total.helper_tokens = total.helper_tokens.saturating_add(turn.helper_tokens);
    total.busy_ms = total.busy_ms.saturating_add(turn.busy_ms);
    if let Some(cost) = turn.cost_micro_usd {
        total.cost_micro_usd = Some(total.cost_micro_usd.unwrap_or(0).saturating_add(cost));
    }
    if turn.context_tokens.is_some() {
        total.context_tokens = turn.context_tokens;
        total.context_window = turn.context_window;
    }
}

/// Cuts long texts so that one tool output cannot flood memory or the UI.
fn clip(mut message: AgentMessage) -> AgentMessage {
    match &mut message {
        AgentMessage::UserText { text, .. }
        | AgentMessage::AssistantText { text, .. }
        | AgentMessage::Error { message: text }
        | AgentMessage::PlanLimit { message: text, .. }
        | AgentMessage::Edited { text, .. } => clip_text(text),
        AgentMessage::ToolResult { output, .. } => clip_text(output),
        AgentMessage::ToolUse { .. }
        | AgentMessage::TurnEnd { .. }
        | AgentMessage::Interrupted
        | AgentMessage::Compacted { .. }
        | AgentMessage::Cleared
        | AgentMessage::CommandStopped { .. }
        | AgentMessage::Reacted { .. }
        | AgentMessage::WentBack { .. }
        | AgentMessage::WentBackUndone
        | AgentMessage::Started { .. } => {}
    }
    message
}

fn clip_text(text: &mut String) {
    if text.len() <= MAX_TEXT_BYTES {
        return;
    }
    let mut cut = MAX_TEXT_BYTES;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let hidden = text.len() - cut;
    text.truncate(cut);
    text.push_str(&format!("\n… {hidden} more bytes not shown"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: String) -> AgentMessage {
        AgentMessage::AssistantText {
            at_ms: None,
            text,
            parent: None,
        }
    }

    #[test]
    fn long_texts_are_cut_on_a_character_boundary() {
        let mut transcript = Transcript::new();
        // Two-byte characters after one byte: the limit falls inside one.
        let output = format!("a{}", "é".repeat(MAX_TEXT_BYTES));
        let kept = transcript.push(AgentMessage::ToolResult {
            tool_use_id: "t".into(),
            output: output.clone(),
            is_error: false,
            parent: None,
        });
        let AgentMessage::ToolResult { output: cut, .. } = &kept else {
            panic!("unexpected {kept:?}");
        };
        let shown = MAX_TEXT_BYTES - 1;
        assert_eq!(
            *cut,
            format!(
                "{}\n… {} more bytes not shown",
                &output[..shown],
                output.len() - shown
            )
        );
        assert_eq!(transcript.messages(), std::slice::from_ref(&kept));
    }

    #[test]
    fn each_run_of_user_texts_is_one_turn_also_when_restored() {
        let user = |text: &str| AgentMessage::UserText {
            at_ms: None,
            text: text.into(),
            from: crate::protocol::agents::MessageFrom::Person,
        };
        let mut transcript = Transcript::new();
        assert_eq!(transcript.turns(), 0);
        for message in [user("a"), user("note"), said("x".into()), user("b")] {
            transcript.push(message);
        }
        assert_eq!(transcript.turns(), 2);
        let all = transcript.messages();
        let restored = Transcript::restore(all.clone(), 4, TurnUsage::default(), 0);
        assert_eq!(restored.turns(), 2);
        assert!(restored.turns_known());
        // Numbers go on from the latest one known, so they never repeat.
        let restored = Transcript::restore(all.clone(), 4, TurnUsage::default(), 7);
        assert_eq!(restored.turns(), 7);
        // Restored from its end, it counts its turns over the store's
        // messages when asked.
        let mut restored = Transcript::restore(all[2..].to_vec(), 4, TurnUsage::default(), 0);
        assert!(!restored.turns_known());
        assert_eq!(restored.seq(), 4);
        assert_eq!(restored.first_seq(), 3);
        restored.count_turns(&all);
        assert_eq!(restored.turns(), 2);
        assert!(restored.turns_known());
    }

    fn asked(text: &str) -> AgentMessage {
        AgentMessage::UserText {
            at_ms: None,
            text: text.into(),
            from: crate::protocol::agents::MessageFrom::Person,
        }
    }

    #[test]
    fn memory_keeps_the_end_and_all_of_the_latest_turn() {
        let mut transcript = Transcript::new();
        transcript.push(asked("first"));
        for n in 0..KEPT {
            transcript.push(said(n.to_string()));
        }
        // The first turn is still the latest: all of it stays.
        assert_eq!(transcript.messages().len(), KEPT + 1);
        transcript.push(asked("second"));
        // A new turn lets the old one go, down to the last KEPT messages.
        assert_eq!(transcript.messages().len(), KEPT);
        assert_eq!(transcript.first_seq(), 3);
        // The numbers count the messages that went too.
        assert_eq!(transcript.seq(), KEPT as u64 + 2);
        for n in 0..MAX_MESSAGES {
            transcript.push(said(n.to_string()));
        }
        // One turn longer than the limit keeps only the limit.
        let messages = transcript.messages();
        assert_eq!(messages.len(), MAX_MESSAGES);
        assert_eq!(messages.last(), Some(&said((MAX_MESSAGES - 1).to_string())));
    }

    #[test]
    fn a_restore_keeps_the_latest_turn_from_its_start() {
        let mut messages = vec![said("old".into()), asked("go")];
        messages.extend((0..KEPT).map(|n| said(n.to_string())));
        let restored = Transcript::restore(messages, 10_000, TurnUsage::default(), 0);
        assert_eq!(restored.messages().len(), KEPT + 1);
        assert_eq!(restored.messages()[0], asked("go"));
        assert_eq!(restored.seq(), 10_000);
    }

    #[test]
    fn usage_adds_up_over_turns() {
        let mut transcript = Transcript::new();
        let turn = |cost| AgentMessage::TurnEnd {
            usage: TurnUsage {
                input_tokens: 10,
                output_tokens: 2,
                cost_micro_usd: cost,
                helper_tokens: 5,
                busy_ms: 100,
                ..TurnUsage::default()
            },
            point: None,
        };
        transcript.push(turn(None));
        assert_eq!(transcript.usage().cost_micro_usd, None);
        transcript.push(turn(Some(500)));
        transcript.push(turn(Some(250)));
        assert_eq!(
            *transcript.usage(),
            TurnUsage {
                input_tokens: 30,
                output_tokens: 6,
                cost_micro_usd: Some(750),
                helper_tokens: 15,
                busy_ms: 300,
                ..TurnUsage::default()
            }
        );
    }
}
