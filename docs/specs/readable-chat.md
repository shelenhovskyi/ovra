# Readable task conversation

Status: approved by the owner (2026-12-04) as variant A, "cards in place",
from the full-chat prototype (not in the repo:
`/mnt/project-files/ovra/readable-chat/full-chat.html`), with a Reply in
chat on every card.

## Problem

A task's conversation reads as long prose. Needs you is paragraphs with no
numbers and one answer for all of them through the message box; a part's
question is told again by the lead and answered elsewhere, and the answer
shows as a grey "Answered: …" line. What worked and what failed hides in
paragraphs, and runs of tool steps and Ovra's notes about shared files fill
screens.

## What the person sees

1. **An answer in one line.** A report with `## Status` shows its first
   paragraph as the answer's line, its status lines as chips (done, failed,
   waiting, the icon carries the kind) and the rest of the result under
   Details. Find in the conversation opens Details. Since 2026-12-07 the
   role text (`agents/roles/answers.md`) no longer asks for `## Status`
   or `Decided:` lines (owner: they repeated each turn and read as
   noise); agents answer in plain text, and older reports still show so.
2. **Needs you as numbered cards.** Each request is a card with its number,
   a type icon (do, question, approval), a one-line title, details folded,
   and its answer inside: option buttons, Done for an action, words in a
   field. Each card has Reply in chat, which quotes the card in the message
   box. An answered card becomes a chip with its number and the answer,
   with Change until the agent takes it. The board's questions are cards
   in place too: the conversation's last message, scrolling with it and
   pushed to its end by new lines until answered, never pinned above the
   reply box (owner, 2026-12-08). A question whose options combine
   (`ask` with `multiple`, or a report item ending in `(pick any)`) shows
   them as checkboxes with one Answer, the suggested one ticked; its
   answer lists the picked options joined by "; ", and the answered card
   ticks each of them (owner, 2026-12-08).
3. **Requests with a type.** The board's `ask` takes a kind, a title and,
   for an action, the Done label and a fallback; a lead that passes on a
   part's question links it instead of writing it again, so one answer
   answers both.
4. **Short step runs.** A repeated "command, then read its screenshot" run
   reads as one line with thumbnails; the live run shows only its latest
   step; Ovra's notes that parts changed the same files are one chip with
   the files grouped by folder.
5. **The same everywhere.** The Needs you menu, notifications and the phone
   show the same cards.

Each step lands on `main` on its own.

## Speakers (owner, 2026-12-06)

The conversation is a dialog, as on the Coordinator page: the person's
messages are bubbles on the right, the agent's text sits on the left with no
name over it. The agent's real name (Claude, Gemini, Codex) is said once, in
the reply box ("Message Claude"). Screen readers still hear each speaker.
Other voices keep a visible name: Coordinator, Ovra and Subagent.
