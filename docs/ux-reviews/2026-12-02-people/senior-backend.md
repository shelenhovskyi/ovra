# Senior backend developer (Andrii): people

Build: `main` 319269d, headless, Playwright Chromium, 1440x900 (also 1280x800,
1920x900, 1920x1000), scripted fake agent.
Scope: first screen, giving tasks, requests, review (Show changes, Keep, Ask
for changes with line comments, Discard, Undo), split tasks, side panel,
palette, Settings > Keyboard, coming back after a reload.
Fixtures: `small`, `monorepo`.

## Summary

Andrii can do his job: for a single-agent task, "ready" to "kept" is two keys
(Alt+J, Ctrl+Shift+K), and a line comment reaches the agent as
`NOTES.md:1: ...`. The flow breaks on split tasks, where Alt+J and Keep stop
working and every part takes three clicks. Reading a diff is also slow: the
side shows 37 columns of code at 1440 px, the wide view needs the mouse and
opens on the summary, and line comments and most review actions have no key.
It feels quick in the happy path and mouse-bound everywhere else.

## Findings

### SB-1 major: On a split task Alt+J and Ctrl+Shift+K stop working; each part costs three clicks

- **Area:** ui/src/needs (walk), ui/src/centre, ui/src/review
- **Size:** flow change
- **Steps:** 1. Monorepo, Coordinator box: "Tidy the project: docs, tests and
  lint", Ctrl+Enter. 2. When the three parts are Ready, press Alt+J four times,
  with Ctrl+Shift+K after each. 3. Do the same review with the mouse.
- **Expected:** Alt+J goes to the next part that waits, and Ctrl+Shift+K keeps
  the part whose diff is in the side, as it does for a single-agent task.
- **Actual:** Alt+J lands on the parent task every time, with focus on its
  list row. Ctrl+Shift+K does nothing, although the side already shows the
  docs part's diff (`sb1-split-parent-alt-j-stuck.png`; log: the dock stays at
  "3 parts wait for review. | Review lint" through all 8 presses). With the
  mouse, three parts took 10 actions (row, then Review X, Keep and back for
  each part). The parent offers the parts in reverse order (lint, tests,
  docs), not the order the side's chips show. The parent's transcript still
  says "Three workers are on it", "Worker docs asked for review and ended its
  turn" and "Started worker lint", using the retired word "worker". Still open
  (concept-c #2).
- **Why it matters for Andrii:** half of his work is split tasks. He hands
  over a task to save time and then pays 10 clicks to land it.
- **Suggested fix:** (a) make each waiting part its own entry in the Alt+J
  walk, open the part, and let Ctrl+Shift+K keep it; or (b) give the parent's
  dock a "Keep all" with Ctrl+Shift+K and per-part chips that can be unticked.
  Either way, list parts in the side's chip order and replace "worker" in the
  parent's notices.

### SB-2 major: The diff is 37 columns wide; the wide view is mouse-only and opens on the summary

- **Area:** ui/src/side, ui/src/review (ReviewTab, FilePane)
- **Size:** flow change
- **Steps:** 1. Start a One agent task and wait for Ready. 2. Press Alt+J. 3.
  Measure the side's diff. 4. Click Expand. 5. Repeat at 1920 px.
- **Expected:** a diff about as wide as his editor (around 100 columns) with
  the file list, reachable by a key, opening on the first unread file.
- **Actual:** at 1440 px the side is 448 px wide. After the line-number gutter
  (78 px), the 13 px mono code shows **37 columns**, with `white-space: pre`,
  so a typical Rust line scrolls sideways (`sb2-side-diff-37-columns.png`). At
  1920 px the side gets the file list but opens on "Summary · 0 of 1 read";
  Alt+Down (Next file) does nothing because focus sits on the list row. The
  Expand view is what he wants: full width, file list, decision bar with Keep
  (`sb2-expanded-opens-on-summary.png`). But it has no key, the palette finds
  nothing for "expand" or "side" ("Show or hide the side" has no key), it
  opens on the summary again, and it is forgotten for the next task. Still
  open in part (concept-c #4).
- **Why it matters for Andrii:** "time to read a diff" is his main measure.
  Two extra clicks per task, four tasks at a time, many times a day.
- **Suggested fix:** (a) remember the width the person last reviewed at, so
  after one Expand, Show changes and Alt+J open expanded; or (b) give
  `side.toggle` and a new "expand side" command default keys, and open a
  review on its first unread file, not the summary, once the side is wide
  enough to show the file list.

### SB-3 major: Line comments work only with the mouse

- **Area:** ui/src/inbox (HunkDiff.svelte)
- **Size:** small fix
- **Steps:** 1. Open a Ready task's changes. 2. Try to comment on line 1 from
  the keyboard (Tab through the side; 25 Tab stops logged). 3. With the mouse,
  click the line number, type, press Ctrl+Enter.
- **Expected:** a key or Tab stop for "comment on this line"; after Ctrl+Enter
  the focus returns to the line or the diff.
- **Actual:** the line-number button has `tabindex="-1"`. A diff with one part
  has no "Comment" button (`hunks.length > 1` only), so the keyboard cannot
  reach any line. The only hint is a hover tooltip on the number. With the
  mouse it works and the agent gets the line (`review.comment` ...
  `"lines":[{"path":"NOTES.md","line":1,"text":"Use a const here"}]`;
  `sb3-line-comment-mouse-only.png`). But after Ctrl+Enter the focus drops to
  `BODY`, so the next key goes nowhere.
- **Why it matters for Andrii:** "comment on one line" is how he sends work
  back. Reaching for the mouse in the middle of reading costs him every time.
- **Suggested fix:** make the diff a roving-focus list (Up/Down moves between
  lines, `C` or Enter opens the comment form on the focused line); keep the
  part's Comment button even for a single part; after Add comment, return
  focus to the line it was written on.

### SB-4 major: Most review actions have no key and the palette does not find them

- **Area:** ui/src/keys/board-commands.ts (hot spot: its own small task),
  ui/src/review
- **Size:** small fix
- **Steps:** 1. Open a Ready task. 2. Ctrl+K and search "discard", "ask for
  changes", "show changes", "undo", "expand". 3. Press Ctrl+Z after a Keep.
- **Expected:** every decision has a command with a key: Show changes, Ask for
  changes, Discard, Undo, next and previous file.
- **Actual:** only Keep (Ctrl+Shift+K) and Next and Previous file exist. The
  palette returns "New task discard" and "Send discard to <task>" for each of
  those words. "undo" finds only "Files Undo file operation", and Ctrl+Z after
  Keep does nothing. "keep" lists "Editor Keep tab" before "Review Keep
  changes".
- **Why it matters for Andrii:** he expects "every action to have a key and the
  palette to find everything". Today he Tabs 7 to 11 stops to reach "Ask for
  changes".
- **Suggested fix:** register `review.ask`, `review.discard`, `review.undo`
  and `review.show` (and `side.expand`) in `BOARD_COMMANDS` with default keys,
  for example Alt+Shift+A, Alt+Shift+D and Alt+Shift+Z. Let the palette rank
  commands of the open task above "New task <query>".

### SB-5 minor: Alt+J leaves the focus on the list row, not on what needs him

- **Area:** ui/src/needs (walk.svelte.ts `showNeed`), ui/src/review
- **Size:** small fix
- **Steps:** 1. Two Ready tasks, focus anywhere. 2. Alt+J. 3. Alt+Down. 4.
  Tab until the first file.
- **Expected:** the focus lands in the review (the first unread file or the
  decision bar), so Alt+Down/Up and line keys work at once.
- **Actual:** `after AltJ focus=BUTTON "Add retry to the http client R"`, the
  list row. Alt+Down does nothing, and the first file (`NOTES.md +1`) is the
  19th Tab stop. After Keep the focus goes to a `P` ("Kept. Undo is beside
  ..."). Still open in part (concept-c #6).
- **Why it matters for Andrii:** each review starts with a mouse click into
  the diff.
- **Suggested fix:** give the review a `data-need` target (the first unread
  file's row, or the decision bar for a summary-only review) so `showNeed`
  focuses it.

### SB-6 minor: Start is silently disabled while the previous task starts

- **Area:** ui/src/home (new-task.svelte.ts), ui/src/coordinator (Box)
- **Size:** flow change
- **Steps:** 1. Monorepo. Start "Split the billing service into modules"
  (Coordinator), then at once a One agent task. 2. Type the next task and press
  Ctrl+Enter.
- **Expected:** the third task is accepted (started or queued), or the box says
  why it waits.
- **Actual:** Start is grey for 2.2 s (`orchestration.start` took 1.5 s while
  the 8 parts were being set up). In another run it stayed grey for more than
  6 s. Ctrl+Enter in that window does nothing, with no word on screen
  (`sb6-start-disabled-no-reason.png`: the only sign is the Coordinator's
  faint "Thinking..."). In a fast run with pasted prompts, 3 of 8 tasks
  started.
- **Why it matters for Andrii:** he hands over four tasks in a row. A
  keystroke that is swallowed without a word makes him check each one.
- **Suggested fix:** (a) accept Ctrl+Enter while busy and start the next task
  as soon as the previous one is placed (a "Starts next" line under the box);
  or (b) keep Start enabled and give `start` its own queue, so the box never
  blocks on a git worktree.

### SB-7 minor: The Keyboard pane is mostly an editor that this window does not have

- **Area:** ui/src/settings (Keyboard pane), ui/src/editor (command
  registration), ui/src/palette
- **Size:** small fix
- **Steps:** Settings > General > Keyboard.
- **Expected:** the board's keys first (Next thing that needs you, Keep, the
  review keys, Tell the Coordinator), then the rest.
- **Actual:** "Everywhere" starts with Activity log, Agent browser, Close tab,
  Edit selection with agent, Find in file, Focus first and second editor
  group, Move tab left and right, Split editor right... There are about 30
  editor and tab commands, and the window has no editor or tabs. "Keep
  changes" is missing from the pane when no review is open, because it is
  registered only then (`sb4-keyboard-pane-editor-commands.png`). Still open
  (concept-c #14).
- **Why it matters for Andrii:** he learns an app from its key list; this one
  sends him to keys that do nothing.
- **Suggested fix:** list `BOARD_COMMANDS` from the table, not from what is
  registered right now. Leave out editor commands while the list window has
  no editor.

### SB-8 minor: "Needs you" heads rows that need nothing

- **Area:** ui/src/list
- **Size:** small fix
- **Steps:** Keep one task, Discard another; or let an "In my folder" task
  finish with no changes.
- **Expected:** decided tasks leave the "Needs you" group (in place, without
  the list jumping), under a quiet heading or none.
- **Actual:** the list reads "Needs you | Add retry ... Kept | Fix the flaky
  ... Ready for review", "Needs you | Task number 2 ... Discarded", and "Needs
  you | Fix the typo in the readme · No changes". The top bar's count is right;
  the heading is not.
- **Why it matters for Andrii:** he scans the list for what waits. A heading
  that lies makes him read every row's status.
- **Suggested fix:** settle decided rows in place, but under a "Done" (or no)
  heading. The stable order he liked stays.

### SB-9 minor: A toast for every finished task repeats the list, including the task on screen

- **Area:** ui/src/notify
- **Size:** small fix
- **Steps:** start three One agent tasks; send a task back with Ask for changes
  while it is open.
- **Expected:** no toast for what the list already shows, and never for the
  task he is looking at.
- **Actual:** three toasts ("... is done: 1 file changed. Review") stack over
  the bottom of the list (about 260 px at 1440x900) for 6 s each. After Ask
  for changes, a "Task number 1 ... is done" toast appears while Task 1 is
  open (`out-4/43-after-send`). The toasts' Review and Dismiss buttons sit in
  the Tab order after the side.
- **Why it matters for Andrii:** he hates words that cost a second each time,
  and these cover the rows he is about to open.
- **Suggested fix:** skip the info toast when the window has focus and the
  list shows the task, or at least when the task is open; group bursts into
  one toast ("3 ready").

### SB-10 minor: After a reload under load, Ready tasks read "No changes" until the review list arrives

- **Area:** ui/src/list, ui/src/inbox (review loading)
- **Size:** small fix
- **Steps:** monorepo, 3 tasks (one split into 8 parts) still settling. Reload
  the page.
- **Expected:** the rows keep "Ready for review", or show nothing new, until
  `review.list` answers.
- **Actual:** for more than 1.5 s, "Split the billing service" and "Add
  tracing spans" read "No changes" and the top bar says "Needs you · 1"
  instead of 7 (`out-7/71-reload`). Both `review.list` requests (ids 19, 22)
  had no answer when the screenshot was taken. In a calm reload it took
  480 ms, after a flash of "No tasks yet.".
- **Why it matters for Andrii:** coming back to "No changes" on work he knows
  is done makes him think an agent lost its work.
- **Suggested fix:** treat "reviews not loaded yet" as unknown: show the
  session state without the review-derived word until the first
  `review.list`, and no "No tasks yet." before `agents.list`.

### SB-11 minor: One action fetches the same diff five times

- **Area:** ui/src/review, ui/src/inbox
- **Size:** small fix
- **Steps:** Ask for changes with one line comment on a one-file review; read
  the frame log.
- **Expected:** one `review.diff` per file per change.
- **Actual:** between 22:23:05.035 and 05.111 the UI sent `review.diff
  {"id":"r1","path":"NOTES.md"}` 5 times, `review.warnings` 5 times and
  `review.list` 4 times; Discard did the same (ids 178 to 198). For his
  monorepo diffs this multiplies the wait before a diff shows.
- **Why it matters for Andrii:** time to read a diff on a large repository.
- **Suggested fix:** share in-flight requests per `(id, path)` and refetch only
  once on a burst of `review.*` events.

### SB-12 polish: The "How it runs" menu fades in, and its line uses a retired word

- **Area:** ui/src/coordinator (Box.svelte)
- **Size:** small fix
- **Steps:** click "How it runs".
- **Expected:** the menu appears at once; the words match the glossary.
- **Actual:** a 160 ms pop-in plus a 100 ms transition (the screenshot caught
  it half transparent, `out-1/03-how-it-runs-menu`); One agent's line says
  "Works alone in its own copy", and `own copy` is retired ("Separate copy").
- **Why it matters for Andrii:** he picks One agent for every task; the
  animation is paid every time.
- **Suggested fix:** no motion on menus (or under 50 ms); "Works alone in a
  separate copy".

## What worked well

- A single-agent review is two keys: Alt+J opens the next Ready task with its
  changes already in the side, and Ctrl+Shift+K keeps it (about 6.5 s
  including the fake agent's waits). Undo sits beside "Kept".
- Requests answer from the keyboard (Ctrl+Enter to allow, Ctrl+Backspace to
  deny), and the keys are listed in Settings.
- Line comments, once written, travel with Ask for changes and reach the agent
  with path and line ("Comments on lines: - NOTES.md:1: Use a const here"),
  and the rework shows in the same review with "All changes / Last step".
- Discard of a copy asks once, with the focus on "Discard for good", so Enter
  finishes it.
- The expanded view is the right design for him: full width, file list with
  "0 of 1 read", and the decision bar with Keep still visible.
- The list stays stable: kept and discarded tasks settle in place. The page is
  light (about 560 DOM nodes with four tasks), and a calm reload restores
  everything in under 0.5 s.
