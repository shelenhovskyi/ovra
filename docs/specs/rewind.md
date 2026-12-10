# Go back to here: files and conversation

Status: built 2026-12-10 (a task's lead and the Coordinator page not yet). Item 3 of the owner's 2026-12-09 ideas.
Extends `checkpoints.md` (files of a direct session) to task copies and
to the agent's conversation, and replaces its "files only" decision.

## Problem

"Go back to here" today sets back a direct session's files, and the agent
goes on in the same conversation with a note about the undone turns. In a
task copy it is not offered at all, and editing a sent message only sends a
note (README, Known limits). The person wants Claude Code's `/rewind`: back
to before that message, files and conversation, as if the later turns had
not happened, and a way back if it was a mistake.

## How the CLI continues from the middle

`claude --help` (2.1.341) documents `--resume` and `--fork-session` only.
The CLI also takes `--resume-session-at <message id>`: what the Claude
Agent SDK passes for its documented `resumeSessionAt` option ("resume
messages up to and including the assistant message with this uuid"). It is
part of the contract between the SDK and the published binary, run as is,
so it fits ADR 0006: no change to the binary, its files or the login.

- Each top-level `assistant` line on stream-json carries a `uuid` and the
  conversation's `session_id`. The runtime remembers the last one of a
  turn and puts both on the turn's end: `TurnEnd.point`.
- Going back to turn N continues from the point of the turn before N (as
  the conversation was when N started, earlier go-backs counted):
  `--resume <conversation> --fork-session --resume-session-at <message>`.
  The fork leaves the original conversation whole; nothing is deleted.
  Going back to turn 1 starts a new conversation.
- No point known (a transcript from before this, an ACP agent, a turn that
  ended without a reply): the files go back and the conversation goes on
  with the note `checkpoints.md` describes. Not a new session with a
  retold transcript: it would lose the agent's tool context and cost a
  whole prompt, and the note already works.

## Where it is offered

On the person's own messages, in a session the person talks to:

- **A direct session** ("In my folder"): files as `checkpoints.md` says.
- **One agent in its own copy** (a solo task or an attempt, never a part
  of a split task): the copy is set back as a whole to the snapshot taken
  before that turn; nobody else writes there, so nothing is a conflict.
  Snapshots are taken when each turn starts and kept with the task's
  review item (at most 100, let go with the item like its base).
- **Research only**: the conversation alone.

Not offered: a turn before the item's last Keep or take (already in the
person's folder), a part (parts talk to their lead, never the person), a
task's lead and the Coordinator page (v1). A lead goes later, the
simplest way: offered only while none of its parts runs; parts started at
or after that turn are discarded with their copies, and Undo brings them
back with the rest.

## What happens

1. A running turn is stopped first, by the press itself (no "stop first"
   message any more); then the go-back runs.
2. A snapshot of the work dir now, for Undo. The files go back.
3. The transcript gets `WentBack { turn, point, kept }` (`kept`: only the
   files went back). The process, if one runs, is started again on the next
   message (as a new access level is, `relaunch.rs`): the launch finds the
   go-back at the transcript's end (nothing started or ended after it) and
   resumes at its point. A restart in between finds it the same way.
4. The message's text goes back to the box (unless a draft is there).
5. **Undo** (until the next message): the files come back from the
   snapshot, `WentBackUndone` goes on the transcript, and the next launch
   resumes the conversation that was never cut.

## What the person sees

- "Go back to here" stays in the message bar of their own message, and
  works while the agent runs.
- After it, the later messages fold into one line "N later messages
  (undone)", which opens them greyed, and an Undo button on that line. After
  the next message the line stays, without Undo.
- Editing an earlier message (not the latest) offers **Send from here**
  beside Save: go back to that turn and send the new words at once. Save
  still sends the note `edit-message.md` describes.

## What the core keeps

- Transcript entries: `TurnEnd.point`, `WentBack`, `WentBackUndone`.
  Nothing else is stored for the conversation.
- A copy's turn snapshots and its Undo on the review item (orchestration
  state); a direct session's as before (`save_direct`).

## Protocol

- `ResumePoint { conversation, message }`; `AgentMessage::TurnEnd` gains
  `point`; new `AgentMessage::WentBack` and `WentBackUndone`.
- `AgentSpec.resume_at` (services): with `resume`, forks and keeps the
  conversation up to that message.
- `agents.checkpoints`, `agents.go_back`, `agents.undo_go_back` take
  isolated and research sessions too.

## Tests

- Runtime: the point on `TurnEnd` from a fake stream; the flags of a
  launch with `resume_at`.
- Core, fake runtime: a go-back in a direct session relaunches at the
  point and forks; to turn 1 starts anew; undo resumes the old
  conversation; without a point the note goes; a copy's file comes back
  and Undo restores it; a part is refused; a restart keeps the go-back.
- UI: the fold and its Undo; Send from here; going back while busy stops
  first.
