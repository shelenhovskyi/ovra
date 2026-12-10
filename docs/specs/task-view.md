# Task view: the task as the centre

> Amended by ADR 0022 (one "needs you" list).

> Superseded by `docs/specs/redesign-list.md` (ADR 0020); the window it describes was removed on 2026-12-02.

Step 3 of the UI/UX direction the owner approved on 2026-11-29 (layout A,
"Tasks home"; proposal and research in the project files,
`research/ui-ux-2026-11-29/`). The decisions about a task are made inside
the task, where its work is, not in separate panels.

## What the task view shows

- **Steps on one line each.** Each tool call is one line that opens for its
  details. Reads and searches in a row fold into one line ("Read 4 files"),
  and so do finished edits in a row ("Edited 3 files +40 −6"). Commands and
  failures keep a line of their own (`ui/src/agents/steps.ts`).
- **Approval cards in the conversation.** The open task's requests show
  under what the agent said, above the reply box. There is still one
  Approvals section (`ui/src/approvals/Approvals.svelte`); the Agents panel
  gives the open task a slot and the section moves there
  (`ui/src/approvals/place.svelte.ts`), so every safety rule of the cards is
  the same code: the wait before Allow counts, what must have been in
  sight, the keys. A card waits again whenever it moves on screen (into or
  out of the task, or when the conversation or reply box around it changes
  size). Other tasks' requests wait behind one line, "N other tasks need
  you", which opens the oldest one's task; the shortcut and notifications
  open a request's own task first, or the list when that task cannot open
  (another project). The toast for requests stays while some are out of
  sight. With no task open and in a short window (under 560 px tall, zoomed or small), the cards stay at the top of the column as before,
  where they come first.
- **Summary and one decision bar.** When a task is ready, its Done /
  Checked / Left summary and the decision sit together at the top of the
  task, above the conversation, which stays in sight below it. The bar is
  Keep changes, Discard… (asks once, starting on Cancel) and Ask for
  changes; "Open in Reviews", for commits, pull requests and a closer look,
  is a quiet button on the line that says what changed
  (`ui/src/inbox/TaskDecision.svelte`). Keep waits until each file's diff
  has been opened, read from the version Keep lands (the item's
  fingerprint), as in Reviews. A task In this folder has already changed
  the person's files, so its line ends "· in your folder" and Discard… is
  "Undo these changes": one press, because the task then says "Undone. The
  files are back as they were before the task.", names any file that
  changed after the task and so stayed, and offers "Put the changes back"
  (`ui/src/inbox/AfterUndo.svelte`, `review.reject` / `review.undo_reject`
  of the direct item; the core puts back only files it knows are the
  agent's, `orchestration/direct.rs`).
  In the editor, a file such a task changed shows a line above each part
  ("Claude: 1 line added, 2 lines removed") with Keep (the person's mark,
  shared with Reviews) and Undo (`review.discard_hunk`), while the buffer
  holds exactly the file on disk (`ui/src/editor/agent-parts.ts`).
- **What next?** After Keep, the task says "Kept. The changes are in your
  folder." with Undo keep beside it while the keep can still be taken back,
  then one row: What next? New task, Write tests, Open pull request… (a
  worker's kept changes) (`ui/src/inbox/AfterKeep.svelte`; Reviews shows the
  same on a kept item, without "Kept." and New task). It stays until the
  task works again or the keep is undone.
- **Plain reviews only.** The task decides a review only when nothing in it
  needs Reviews' extra checks (`ui/src/inbox/task-decision.ts`): no protected
  files, no git hook or config changes, no files changed outside the agent
  or shared with another agent, no project that moved under the copy, one
  repository, no pull request, a check that passed (or none), no deleted,
  renamed or risky file (dependencies, CI, access), one review for the task,
  at most 8 files. The task also asks the core for Reviews' "look closer"
  warnings (a test deleted, a check silenced); Keep waits for the answer,
  and any warning sends the decision to Reviews. Anything else keeps the
  "Review" button that opens Reviews.

## Try it

A ready task whose project defines servers (`.ovra/servers.json`) shows
"Try it" next to its summary (`ui/src/browser/TryIt.svelte`). One press
starts the servers that do not run yet in the copy the agent worked in (its
worktree, or the main checkout for an agent that works there), waits until
the first one in the file is ready, and shows that server's page in the
agent's own browser, in the browser pane. A page already open there comes
back instead of a new one. The other servers start too (an API the page
calls) but are not waited for. A server that ends before it is ready says so
and points to Servers for its output.

It does only what the person can already do by hand in Servers and the
browser pane, so nothing becomes reachable that was not: the servers run in
their sandbox pod, the page in the session's sandboxed browser behind its
netproxy, through the session's loopback grant (ADR 0008, ADR 0009). It is
not offered where the agent's browser cannot run (`browser.status`), or
once the agent has ended, since its worktree's servers stop with it.
Keeping or discarding stops them as before.

## One count

The title bar shows one "N needs you": permission requests, reviews and the
agent browser's asks together. A press goes to the most urgent, a request
first. The Reviews button has no badge, the Agents header says only how
many agents work, and the More menu is gone: its items are in the palette,
the app menu and the rail (Settings).

## Not in this step

The Tasks / Code window with the task list on the left and changes on the
right (step 4), Settings (step 5) and the first run (step 6).
