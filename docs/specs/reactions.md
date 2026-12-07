# Reactions on messages

Status: built 2026-12-07. The owner asked for emoji reactions both ways, as
in a chat: an agent reacts to the person's message, the person reacts to an
agent's, and the agent learns of it. The owner picked look A (small chips
under the text) from three variants.

## What the person sees

- Under an agent's answer (task conversation, Coordinator conversation,
  phone): chips, one per emoji. The person's own chip is tinted and is a
  button: a press takes the reaction back. The agent's chips only show.
- Beside Copy and Reply on an answer: a React button with six quick emoji
  (👍 👀 ✅ ❤️ 😄 🤔) and More for sixteen others. On the phone a long press
  on the answer opens the six quick ones (44 px targets).
- Under the person's own message, on the right: the agent's reactions
  (👀 "on it", 👍 "got it").
- Nothing is drawn while a message has none. An agent's `react` tool call is
  not a step in the conversation: its chip says it.

## How it is kept

- Task transcripts are append-only, so a reaction is an entry of its own:
  `AgentMessage::Reacted { back, emoji, by, off }`. `back` counts messages
  back from the entry to its target, so the target survives trimming at the
  front. `off` takes the same side's same emoji back. The UI folds these
  entries out of the transcript onto their targets
  (`ui/src/agents/reactions.ts`, `take`).
- A Coordinator line has `reactions` itself; the conversation log is saved
  whole and the changed line goes out again as `coordinator.message`.
- Emoji are checked (`agents/reactions.rs`, `check_emoji`): at most 32
  bytes, no letters, digits, spaces, control or ASCII characters.

## How the agent learns of it

- `agents.react { session, seq, emoji, on }`: the person reacts to an
  answer of the agent (an `assistant_text` without a parent).
  - 👍 or ✅ on the agent's latest answer while it is idle wakes it with an
    Ovra note that this means yes, go on with what it recommended (owner's
    rule: a 👍 agrees with everything in the message). Not for a part of a
    split task (parts never talk to the person), a stopped session or one in
    the terminal fallback.
  - Anything else waits as an Ovra note ("The person reacted ❤️ to your
    message: «first line…»") on the agent's next turn, at most eight.
- `coordinator.react { project, id, emoji, on }`: the same for a
  Coordinator line (not the person's own lines). 👍 or ✅ on the latest
  answer while nothing is being answered writes a hidden `reacted` line and
  answers it; other reactions wait as notes for the next message.
- The phone may call both (`companion.rs`).

## How the agent reacts

- Task agents: the Ovra tool `react { emoji, words? }` reacts to the latest
  message the agent got from the person or its coordinator, or to an
  earlier one containing `words`. The role prompts say to react instead of
  a reply that only acknowledges.
- Coordinator: a `REACT <emoji>` line in its answer reacts to the message
  it answers; an answer that is only that line writes no reply.

## Not done

- Reactions in the exported conversation as chips (export shows the yes
  line only).
- Reactions between agents (a part's reaction to its coordinator's message
  goes nowhere visible but its transcript).
