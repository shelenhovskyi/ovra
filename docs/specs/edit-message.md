# Editing a sent message

Status: built 2026-12-08. The owner asked to edit their own messages in a
task conversation, as in Claude's own app, and for the agent to get an event
about it.

## What the person sees

- Their own message (a bubble on the right) has the same toolbar on hover
  as an agent's answer (`MessageBar`): Reply, Copy and Edit, in one small
  capsule over its top right corner. Reacting to one's own words has no
  use, so no React. On the Coordinator page their lines get the same.
- On the phone a long press on one's own words edits them, in a task and
  in the Coordinator; the line then says "edited".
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
  The same words change nothing. The phone may call it, as it may reply.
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

## The Coordinator

- `coordinator.edit { project, id, text }` changes the words of the
  person's line in place (`Said::You.edited`): the conversation is a list
  Ovra keeps, not a transcript, and a task started again from the line
  should take the new words. The old words live on in the Coordinator's
  own kept conversation and in its note.
- When the Coordinator answers nothing, it hears of the edit at once: a
  `Said::Edited { to }` line (the page draws none) that it answers as the
  person's line, with the same note an agent gets. While it answers, the
  note waits for the person's next message, as reactions wait; a later
  edit of the same line replaces it.
- A line before the person last started over takes no edit: it is no
  longer the Coordinator's conversation. The phone edits no line with
  attachments: they are attached only at the computer, and a task
  started from the line would run the phone's words with them.

## Not done

- An edit while the Coordinator answers that very line reaches it only
  with the person's next message.
