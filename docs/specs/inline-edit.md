# Edit the selection with an agent

Status: implemented (2026-12-02). Item 14 of the 2026-12-02 forgotten
features list (S8), taken by the owner.

## Problem

A small change to a few lines ("rename these fields", "make this loop
async") is a whole task today: a new task, a conversation, a review. In
the editor the person wants to point at the lines, say what to change and
see the change right there.

## What the person sees

- In the editor, select lines and press **Mod+I** (the palette has it too:
  "Edit selection with agent"). Without a selection the cursor's line is
  the selection.
- A one-line box opens above the selection. Enter sends; Escape closes it,
  also while the agent works (the answer is then dropped).
- While it works the box says so. Errors show in the box, which stays open
  with the request, so Enter tries again.
- The new lines replace the selection in the buffer, unsaved, as one edit:
  Mod+Z takes all of it back. Each changed part gets the line the editor
  already shows for an agent's parts (`agent-parts.ts`): what it did,
  **Keep** and **Undo**, the added lines tinted and the removed lines shown
  dimmed under it. Keep removes the line; Undo puts that part's old lines
  back. Typing inside a part keeps it.
- Saving is the person's (or automatic save's), as for any edit.
- A file whose name or text looks secret (the @-context rules) asks first:
  the box says why and offers **Send anyway**.

Nothing else: no task, no transcript, no review item, nothing in Settings.

## How it works

`agents.edit {project, path, text, from_line, to_line, ask, confirmed}`
answers `agents.edited {text}`, the new text of lines `from_line` to
`to_line` (1-based, whole lines), or `agents.edit_needs_include {warning}`
when the file needs the person's Send anyway. `text` is the buffer as the
editor shows it, unsaved edits included.

The core checks the path (`RelPath`, inside the project) and the text with
the @-context checks (`context.rs`: protected paths, secret-like names,
token-like text, the project's secret values). It sends the selection and
up to 16 KiB of lines on each side of it, never the rest of the file, in a
fence longer than any backtick run in the text, and asks for the new lines
alone in one fenced block. It calls `AgentRuntime::ask_once`: one
`claude -p` with no tools, no MCP servers and only the user's own
settings, in a read-only sandbox whose network reaches Claude's hosts only
(as the Coordinator's answers). The account is the project's.

The agent never writes the file: the editor applies the answer to its
buffer. So a direct task in the main checkout, other open editors and the
file on disk are not touched until the person saves.

Limits: the selection is 32 KiB at most, the request 4 KiB, the buffer
1 MiB. The answer is the text between the reply's first opening fence and
its last closing fence (code that holds fences survives), or the end for
an unclosed one; a reply without a fence is refused ("the agent did not
answer with code"), since the runtime trims answers and the first line's
indentation would be lost.

The phone cannot edit (`companion.rs`). Where Claude runs in a terminal
(`claude -p` avoided), `agents.edit` answers `unavailable` and the box says
so.

## Assumptions

- No tools at all rather than a direct session limited to the file: the
  change is to lines the person sees, so the file is the context, and
  without tools there is nothing to approve and nothing to sandbox. A
  bigger change is a task.
- Mod+I, as VS Code's inline chat. Hover at the cursor moves from Mod+I to
  Mod+Alt+I (Ctrl+Shift+Space is the language server's signature help).
- An edit does not count toward the parallel agent limit: it is short,
  has no tools and starts only from the person's action (as side
  questions).
- The account default model. The box has no model picker.
