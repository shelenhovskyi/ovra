# Agent orchestrator: round 11

Build: f20c108 plus the uncommitted disabled-button change in
`ui/src/kit/buttons.css`, headless, Chromium 158.0.8127.36, 1280x800 (also
1024x800 and 1440x800).
Scope: the new design of 2026-11-29: the Tasks | Code switch, the sectioned
task list with status glyphs, the open task in the centre with one-line
steps, the compact inline approval card, "N other tasks need you", the
Done / Checked / Left summary with the one-bar Keep / Discard decision, the
Changes pane, and Settings > Safety levels.
Fixtures: `small` (demo-app), seeded. Most runs used the scripted fake agent
(it writes `NOTES.md` in copies and edits README.md in the folder). One run
used `--claude` with a copy of `edit_allowed.jsonl` whose answer ends in
`Done:` / `Checked:` / `Left:` lines, to see the summary.

## Summary

Andrii can start an "In this folder" task, a "Separate copy" task and a
"Split among agents" task within 4 s, clear every approval from the keyboard
(Alt+Shift+A, then Y) and keep or discard a single copy from inside the task
in one click. The worst problems are about trusting the list. A separate-copy
task is drawn as a fourth worker of the split task. Two tasks that touch the
same file throw a Svelte error on every update and give the Changes pane the
wrong count. Once a result is kept or discarded, nothing in the task or the
list says which. The compact card and the decision bar feel fast and calm.
The list around them still jumps, repeats itself, and leaves him guessing
which rows really need him.

## Findings

### ORCH-1 major: a "Separate copy" task is drawn as a worker of the task above it

- **Area:** ui/src/agents (AgentsPanel.svelte, `li class:worker`; rows.ts)
- **Steps:** 1. In Tasks, start "Fix the typo in README" (In this folder).
  2. **+** (New task), start "Write the notes in a copy" (Separate copy).
  3. **+**, start "Write the notes, split" (Split among agents).
- **Expected:** Three top-level tasks, each at the list's left edge. Only
  docs, tests and lint are indented under "Write the notes, split".
- **Actual:** "Write the notes in a copy" is indented 20 px (x=36, like the
  workers) and sits right after "lint", so it reads as the split task's
  fourth part (`s2/13-three-started.png`, `s4/31-open-Write-the-notes-split.png`).
  With only the first task running it is already indented under "Fix the
  typo" (`s2/12-taskB-started.png`). The cause is `class:worker` applied to
  any `role.kind === "worker"`, and a separate copy is a worker with
  `coordinator === null`. Its approval card is also headed "agent"
  (`s5/40-card.png`), the name that `rows.title` already hides.
- **Why it matters for Andrii:** he reads the list's structure to know what
  belongs together. Here he thinks a split has four parts, and he expects
  Keep on the split task to cover the copy too.
- **Suggested fix:** Indent only workers with a coordinator
  (`role.kind === "worker" && role.coordinator !== null`). Give the card the
  same title the row uses, or no name line at all, for a separate copy.

### ORCH-2 major: two tasks that change the same file throw Svelte errors on every update, and the Changes pane shows the wrong count

- **Area:** ui/src/agents (AgentsPanel.svelte, `taskFiles` and
  `{#each taskFiles as file (file.path)}`)
- **Steps:** 1. Start the three tasks from ORCH-1. 2. Allow every request.
  The split task's three workers each write `NOTES.md`. 3. Open "Write the
  notes, split".
- **Expected:** The Changes pane lists each worker's `NOTES.md`, named by
  worker (docs, tests, lint), with "Changes 3".
- **Actual:** `session.log` has `pageerror https://svelte.dev/e/each_key_duplicate`
  17 times in under 2 s, right after `review.list` returns several reviews
  that all contain `NOTES.md`, and again each time the task opens (`s3`,
  `s4`). The pane says "Changes 1" with a single `NOTES.md +1 −0`
  (`s4/31-open-Write-the-notes-split.png`), while the task's own bar says
  "3 changes wait for your review". The rest of the UI kept working, but
  each throw is an aborted render pass.
- **Why it matters for Andrii:** parallel agents often touch the same file,
  so this happens all the time. The pane meant to answer "what did this task
  change" gives the wrong number, and he cannot see from it which worker
  changed what.
- **Suggested fix:** Key by `${item.id}:${file.path}` and show the worker's
  name on each line when a task has more than one review. Add a unit test
  with two workers that change the same path.

### ORCH-3 major: after Keep or Discard, the task does not say which one he chose

- **Area:** ui/src/agents (task header, row state) with ui/src/inbox
  (TaskDecision.svelte) and ui/src/notify (toasts). Related to the parallel
  thread on buttons after review.
- **Steps:** 1. Start "Draft notes A" (Separate copy), allow its write, then
  Discard… > Discard the changes. 2. Start "Draft notes B" the same way and
  press Keep changes. 3. Look at both rows and both tasks.
- **Expected:** Each task says "Kept, 1 file in your folder" or "Discarded",
  and the row says so too (for example "Kept" in the Done section). The
  toast for "is done: 1 file changed · Review" goes away once he decides.
- **Actual:** Both rows say "Done" with the same glyph, and both task headers
  say "Done". The decision bar just disappears, leaving the old "Wrote
  NOTES.md" step (`s9/85-kept.png`, `s5/43-keep-early.png`). Both toasts
  ("Draft notes A is done: 1 file changed." with **Review**) stay on screen
  after the decision. At 1280 they cover the reply box, and at 1440 they
  cover the task's Archive button (`s9/84-decision-1440.png`). The only way
  to tell which changes he kept is to check whether `NOTES.md` exists.
- **Why it matters for Andrii:** he decides on ten results in a row and
  must be able to scan back over what he kept. A stale **Review** on a
  discarded task invites a click that leads nowhere.
- **Suggested fix:** Keep the decision's outcome in the task (one line where
  the bar was: "Kept · 1 file" / "Discarded", with Undo while possible) and
  in the row's state. Dismiss a task's "done … Review" toast when its review
  is decided.

### ORCH-4 major: opening the new-task box while a request waits pulls the card above the whole view and shifts the list 268 px

- **Area:** ui/src/approvals (place.svelte.ts) and ui/src/agents
  (AgentsPanel.svelte, start form)
- **Steps:** 1. Start a task in Tasks and let it ask "Run ls -la". 2. Press
  **+** (New task) to start the second task.
- **Expected:** The task list stays where it is. The waiting request stays
  in its task row ("Approve") or as one line above the form.
- **Actual:** An "Approvals (1 waiting)" block with the full card and a
  full-width "No sandbox" line appears above the "Agents" header. Everything
  moves down: the list's first row goes from y=120 to y=388, and back to
  y=120 the moment the new task opens (`s2/11-new-form.png`, `s6`
  session.log "settle 0/1"). For about 250 ms a row "Session s6 · Waiting
  its turn" shows a raw id before its title arrives.
- **Why it matters for Andrii:** starting task after task is his main
  action. The list he watches jumps twice for each one, and the card he
  meant to deal with later fills the top of the screen.
- **Suggested fix:** With no task open in Tasks (two-pane layout), show the
  waiting requests as "N tasks need you" above the form, or keep them in the
  list's rows. Do not place a full-width section above the panel. Hold back
  a new row until its title is known.

### ORCH-5 major: Settings > Safety "Ask before commands" changes nothing when there is no sandbox, and does not say so

- **Area:** ui/src/settings (SafetyPane.svelte) with crates/core
  (`policy/quiet.rs`, `QUIET_SANDBOXES`)
- **Steps:** 1. Ctrl+, > Safety. 2. Pick "Ask before commands" ("Edits a
  separate copy without asking."). 3. Close Settings and start "Write the
  notes in a copy" (Separate copy).
- **Expected:** Either the write in the copy runs without a question, or
  Settings says up front that the level needs the bubblewrap sandbox, which
  is missing here (the level is then disabled or marked "no effect on this
  computer").
- **Actual:** The radio stays on "Ask before commands". The only note is
  "Keys, pushes and protected files still ask. Linux only for now." on a
  Linux machine. The copy's write still asks, with a "No sandbox" chip
  (`s7/63-safety-middle.png`, `s7/64-own-after-level.png`). Quiet mode only
  applies under a sandbox whose name starts with "bubblewrap".
- **Why it matters for Andrii:** he sets this up to stop babysitting
  separate copies. He believes it is on, then wonders why he still gets
  every question, and may raise the level to "Work on its own", which does
  nothing either.
- **Suggested fix:** Ask the core whether quiet mode can apply here
  (sandbox name or setup check). When it cannot, say "Needs the sandbox,
  which is not available on this computer · Setup check" under the levels
  and disable the two quiet levels.

### ORCH-6 major: a failed task is filed under "Done"

- **Area:** ui/src/agents (rows.ts, `rank`)
- **Steps:** Run with `--claude` pointing at a fixture the sandbox cannot
  read, so the task fails at start (any start failure behaves the same).
  Look at the list.
- **Expected:** A failed task is in "Needs you" (or its own "Failed"
  section): it needs a person to retry or read the error.
- **Actual:** "Done 1" holds the failed task, with a red glyph and "Failed:
  claude exited with exit sta…" (`s8` first run, `failure.png`). `rank()`
  gives failed sessions 4, the same as finished ones. The same error is also
  shown in the form and in a long toast.
- **Why it matters for Andrii:** he skips the Done section when he triages.
  A failed task among finished ones goes unseen until he wonders why its
  result never came.
- **Suggested fix:** Rank failed (and stopped-with-error) tasks with
  "Needs you" and give them a "Retry" or "See error" chip. Cover it in the
  `rows.test.ts` ordering test.

### ORCH-7 minor: "N needs you" counts reviews, the list's "Needs you" section does not, and the count goes up while he approves

- **Area:** ui/src/shell (TitleBar.svelte) and ui/src/agents (rows.ts).
  Owned by parallel thread: duplicate signals (attention counters).
- **Steps:** Start the three tasks from ORCH-1 and answer each request with
  Alt+Shift+A, Y.
- **Expected:** One meaning for "needs you" everywhere, and the count goes
  down while he answers.
- **Actual:** The title bar reads 3, 4, 5, 5, 4 needs you while he answers
  requests (`s3` session.log, steps 0-5), because finished reviews join it.
  After the last request it says "4 needs you" while the list has no "Needs
  you" section at all, only "Ready for review 2" (`s3/21-step-6.png`). The
  inbox button says "Reviews, 4 waiting" too. One request is shown up to
  five times: the title bar count, the "Needs you" heading, the row's
  "Needs you" sub-line, the "Approve" chip, and the header's "Needs you".
  The chip and sub-line make most 340 px rows wrap to two lines ("Fix the
  typo in / README").
- **Why it matters for Andrii:** he cannot trust the count to tell him he
  is done. The repeated words cost list space he needs for ten tasks.
- **Suggested fix:** Either the section holds everything the count counts,
  or the count says "3 to approve · 4 to review". Drop the row's sub-line
  when the chip already says it.

### ORCH-8 minor: a split task whose workers are still working shows the "done" glyph

- **Area:** ui/src/agents (rows.ts, `glyph`)
- **Steps:** Start "Split among agents" and watch its row while the workers
  run or wait.
- **Expected:** The task's glyph shows working (or needs you, when a worker
  waits).
- **Actual:** "Write the notes, split · Workers are on it · 0 of 3 done"
  has the same outlined check glyph as finished workers (`s2/13-three-started.png`).
  The coordinator itself is idle, so `statusKind` says done.
- **Why it matters for Andrii:** he scans glyphs, not text. A check mark on
  a task that has not started tells him to skip it.
- **Suggested fix:** Take a coordinator's glyph from its workers: needs you
  if any waits, working if any works, ready when all ask for review.

### ORCH-9 minor: split tasks, and any tasks that touch the same file, never get the in-task Keep / Discard

- **Area:** ui/src/inbox (task-decision.ts)
- **Steps:** Run the three tasks from ORCH-1 to the end, then open each one.
- **Expected:** At least the separate copy, which is a single review of one
  file, can be decided in the task.
- **Actual:** Each task only has "N changes wait for your review ·
  Review", which switches to Code and Reviews
  (`s4/31-open-Write-the-notes-split.png`). This follows the spec ("one
  review for the task", "no files shared with another agent"), but in the
  persona's normal day, where several agents touch the same files, the fast
  path almost never shows. With one copy alone it works well (see "What worked
  well").
- **Why it matters for Andrii:** his flow is to review each result quickly
  in Tasks. Here every result sends him to Code.
- **Suggested fix:** For a split task, show one bar per worker (worker name,
  files, Keep / Discard). For a file shared with another task, show the
  decision with a "also changed by <task>" warning instead of hiding it.
  This needs the owner to weigh it against the spec's safety reasons.

### ORCH-10 minor: an "In this folder" task's edits never show in the Changes pane

- **Area:** ui/src/agents (sessions.svelte.ts `changes()`, AgentsPanel
  `taskFiles`)
- **Steps:** Run the `--claude` summary run (In this folder, Edit
  README.md) and open the finished task at 1280 px.
- **Expected:** The tasks-window spec says the pane shows "else what it
  changed in the folder": README.md +1 −1.
- **Actual:** No Changes pane (`s8/71-summary.png`). `changes()` reads only
  open reviews, and a direct session has none. The only trace is the step
  "Edited README.md +1 −1" in the conversation.
- **Why it matters for Andrii:** direct tasks change his real checkout, and
  those are exactly the changes he most wants listed.
- **Suggested fix:** Fill the pane from the session's own edit steps (or
  its checkpoint diff) when no review exists, with each file opening its
  diff in Code.

### ORCH-11 minor: names automation trips over

- **Area:** ui/src/agents and ui/src/focus (ViewSwitch)
- **Steps:** In Tasks with a task open, query `getByRole("button", { name:
  "Tasks" })`, then look for the open row and the list region.
- **Expected:** Unique names, the open task marked, the list findable as a
  region.
- **Actual:** Two buttons are named "Tasks": the view switch, and the "‹
  Tasks" back link in the centre, which only closes the task. The open row
  is highlighted visually but has no `aria-current`. The only landmark is
  "Approvals (1 waiting)", and the task list is not a region or a navigation.
  Rows have `data-session` (good) but no test id. The panel header still says
  "Agents" in a view called Tasks. "Always allow README.md here" also matches
  `name: "Allow"`, so non-exact lookups of Allow hit two buttons.
- **Why it matters for Andrii:** he drives Ovra from scripts and agents.
  Two same-named controls and an unmarked selection make scripts brittle.
- **Suggested fix:** Rename the back link "Close task" (or drop it in the
  two-pane layout, where the list is visible). Set `aria-current="true"` on
  the open row. Wrap the list in `<nav aria-label="Tasks">`. Title the
  header "Tasks" in the Tasks view.

### ORCH-12 minor: Settings has no button in Tasks

- **Area:** ui/src/shell (TitleBar.svelte)
- **Steps:** Open a project in Tasks and look for Settings.
- **Expected:** A visible way to reach Settings (the spec says Settings
  opens over either view).
- **Actual:** The gear exists only in Code's rail and on the start screen
  (`{#if !workspace.project}`). In Tasks, Settings can only be opened with
  Ctrl+, or the palette.
- **Why it matters for Andrii:** Tasks is now home. Safety levels and the
  agent cap are things he changes from there.
- **Suggested fix:** Show the Settings button in the title bar in Tasks,
  next to the inbox.

### ORCH-13 minor: "Deny and explain…" does not send on Enter, and Allow stays live beside the typed denial

- **Area:** ui/src/approvals (Approvals.svelte)
- **Steps:** On "Edit README.md", press Deny and explain…, type "Use the
  docs folder instead", then press Enter.
- **Expected:** Enter (or Ctrl+Enter, as in the task box) sends the denial.
  While he writes one, Allow is out of the way.
- **Actual:** Enter adds a new line, and he must click "Send denial"
  (`s6/53-denied.png`). Deny and Allow stay fully active above the message
  box, one row above "Send denial".
- **Why it matters for Andrii:** denying with a reason is his main way to
  steer, and he does it from the keyboard.
- **Suggested fix:** Ctrl/Cmd+Enter sends (shown as a hint), Escape cancels,
  and Allow is disabled while a denial is being written.

### ORCH-14 minor: "No sandbox" is said three times around one card, and "1 thing to check" comes and goes

- **Area:** ui/src/agents and ui/src/approvals. Owned by parallel thread:
  sandbox warnings.
- **Steps:** Open any task while a request waits (fake agent, no sandbox).
- **Actual:** The header says "No sandbox: the agent can change anything you
  can". The card has a "No sandbox" chip, and in the split task the group
  line above the card adds another (`s2/13-three-started.png`). The header's
  "⚠ 1" ("1 thing to check") is there at first and gone after a few seconds
  of work in some runs (`s2` vs `s4`).
- **Suggested fix:** Say it once per task (header) and drop the chip on
  cards when the header already says it. Keep the attention chip steady.

### ORCH-15 polish: a one-line write shows "+2" in the step and "+1 −0" in the diff

- **Area:** ui/src/agents (steps.ts, `lineCount`)
- **Steps:** Let a separate copy write `NOTES.md` ("Notes from a
  worker.\n").
- **Actual:** The step reads "Wrote NOTES.md +2". The decision bar and the
  Changes pane read "+1 −0" (`s5/42-decision.png`). A trailing newline is
  counted as a line.
- **Suggested fix:** Ignore a final empty segment in `lineCount`, and show
  "−0" too, to match the other places.

### ORCH-16 polish: empty space and repeats in the Tasks view

- **Area:** ui/src/shell (footer) and ui/src/agents. The Code side is owned
  by parallel thread: decluttering the Code screen. The summary repeat is
  owned by parallel thread: duplicate signals.
- **Actual:** A 36 px empty band under the panel in both views. It is an
  empty 28 px `footer` whose status is a 1×1 px element
  (`s10` session.log). The decision bar's diff and counts stop at 440 px
  inside a 620 px card. The Done / Checked / Left summary is printed again
  directly below, as one run-on line in the agent's last message
  (`s8/71-summary.png`).
- **Suggested fix:** Give the band back to the panel, or use it for the
  connection state. Let the diff fill the bar. Fold the agent's own summary
  lines when the Summary block shows them.

## What worked well

- The compact approval card. It is one line of title, one line of reason,
  Details, Deny and explain…, then Deny / Allow, and at about 180 px it
  fits under the conversation even at 1024 px. Alt+Shift+A jumps to the
  next request's own task and Y answers it. Six requests across three tasks
  took about 7 s from the keyboard, including the 500 ms wait before each
  Allow.
- "2 other tasks need you" is a real button and opens the oldest waiting
  task.
- The decision bar for a single copy has the diff inline, then Keep
  changes, Discard…, Ask for changes and In Reviews in one row. It is
  reached in 4 Tabs from the task's row. Discard… asks once, with focus on
  Cancel. Keep lands at once.
- Sections keep a sensible order. Inside a section the rows did not shuffle
  while the workers ran (12 samples over 3 s). Arrow keys move through the
  rows.
- The Changes column appears at 1280 and 1440, not at 1024, as the spec
  says, and its numbers are clear.
- Tasks | Code with Ctrl+E is instant both ways, and nothing in Code is
  lost.
