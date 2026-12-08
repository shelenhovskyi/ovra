# Editing a sent message

Status: built 2026-12-08. The owner asked to edit their own messages in a
task conversation, as in Claude's own app, and for the agent to get an event
about it.

## What the person sees

- Their own message (a bubble on the right) has the same toolbar on hover
  as an agent's answer (`MessageBar`): Reply, Copy and Edit, in one small
  capsule over its top right corner. Reacting to one's own words has no
  use, so no React. On the Coordinator page their lines get Reply and Copy.
- Edit turns the bubble into a field holding the message's words, with
  Cancel and Save. Enter saves, Shift+Enter breaks the line, Escape cancels.
- The bubble then shows the new words, and its time line under it says
  "edited" ("17m ago · edited"). The old words stay in the transcript, not
  on screen.

## How it is kept

- Transcripts are append-only, so an edit is an entry of its own:
  `AgentMessage::Edited { back, text }`. `back` counts messages back from
  the entry to the person's message, as `Reacted` does; the latest edit of
  a message has the last word. The UI folds these entries onto their
  targets (`ui/src/agents/reactions.ts`, `take`).
- Only the person's own message (`user_text` from the person, not a
  subagent's, Ovra's or a coordinator's) takes an edit, in a session the
  person talks to: never a part of a split task.

## How the agent hears of it

- `agents.edit_sent { session, seq, text }` (`crates/core/src/agents/edits.rs`).
  The same words change nothing. The phone may not call it yet.
- The agent gets an Ovra note, at once when its process runs (as a new turn
  when it is idle, after the current one when it works):
  "The person edited their message «first line of the old words…». It now
  reads: <edited>…</edited>". It is told to take the new words as what the
  person meant and to say what changes in its answer, if anything.
- A session that has no process (stopped, ended, in the terminal fallback)
  gets the note with its next message, as reactions wait.
- The CLI's own history is never rewritten: Claude keeps both versions and
  the note says which one counts. A rewind would lose the agent's work
  since then, and Go back to here already offers that.

## Not done

- Editing the person's lines on the Coordinator page.
- Editing on the phone.
