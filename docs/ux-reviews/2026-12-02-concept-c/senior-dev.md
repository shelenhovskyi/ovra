# Senior developer / tech lead (agent orchestrator): concept C "new window"

Build: d94586a plus the local ListShell CSS fix from the round brief, headless,
fake agent, Chromium 1243 (Playwright 1.63), 1440x900 and 1100x700, light and dark.
Scope: list, Coordinator page and box (Options menu), task centre and header,
side (Changes, Files, Terminal, Preview, Activity; Task's copy / Your project;
Side / Half / Full), review dock (Keep / Ask for changes / Discard, read count,
Undo), Stop, Earlier tasks, palette, Needs you, harsh data (12 tasks, 90-character
titles, a 37-file change). Fixtures: `small` (seeded).

Note on timing: while this review ran, six fixes landed on `main` after the build
I tested (5f5166d, 74718d6, 783992c, b0194a8, e77cdc7, 6f90525). I did not
rebuild, as the brief asks. Findings those commits seem to address are marked
"fix on main, not re-verified". Their severity is what I saw on the build.

## Summary

Andrii can start ten tasks and review a single-agent task from start to finish.
Half width with the read count and Alt+Up/Down is a good place to read a big
change. Running several tasks at once, especially split ones, falls apart on
this build. A second task typed quickly after the first one gets cut. Every
"go to what needs me" route outside the list opens nothing (the parent's
"Review <part>", Next, the Needs you list, Earlier tasks). The parent task's
header says "Activity" when its parts have changes. At Side width (and at any
width at 1100) the diff is too narrow to read. With 10+ tasks the list shows
four rows per task with identical names, so only five tasks fit on screen and
nothing (agent or person) can tell "docs" from "docs". It feels promising but
not ready for a lead who judges dozens of results a day: too many clicks and
too little on screen per decision.

## Findings

### DEV-1 blocker: the next task typed right after Enter is cut; with 8 tasks running only "cache" is left of "Tenth task: fix the CI cache"

- **Area:** ui/src/coordinator (the Box) and ui/src/home/new-task.svelte.ts
- **Steps:** 1. Start 8 tasks from the Coordinator box. 2. Type "Ninth task: update the changelog", press Enter. 3. Type the next task straight away at a normal speed (40 ms per key): "Tenth task: fix the CI cache". 4. Wait 3 s.
- **Expected:** The box empties as soon as Enter is pressed, and everything typed after that stays in the box.
- **Actual:** The box keeps the old text while the start is in flight, then clears it all when the start returns. What was typed in between is lost, and the box ends up holding "cache". A second Enter during the start does nothing and says nothing. The time the box is busy grows with load: 74 ms for the 1st task, 0.8 s for tasks 2 to 5, 1.0 to 1.3 s for 6 to 10, 2.5 s and 2.9 s for tasks 11 and 12 (measured until the box was empty). With 300 ms between sends, 3 tasks sent gave 1 started (`orchestration.start` was sent once). Screenshot `senior-dev-draft-wiped-second-task-1440.png`.
- **Why it matters for a lead:** Firing off tasks one after another is his main way of starting work. Losing text without a word, or sending "cache" as a task, breaks his trust in the box. Same as ADHD-1.
- **Suggested fix:** Take the text out of the box when Enter is pressed. If the start fails, put the text back above anything typed since. Clear only the body that was sent, never `this.text = ""`. (small) Fix on main (74718d6), not re-verified.

### DEV-2 blocker: in a split task, every route to a waiting part except the list rows opens nothing

- **Area:** ui/src/task/Footer.svelte (used by ui/src/centre), ui/src/needs (walk, NeedsButton), ui/src/notify, ui/src/list (Earlier tasks)
- **Steps:** 1. Start "Write release notes for the README" (it splits into docs, tests, lint). 2. Open the parent and press "Review lint" in the dock. 3. Press Alt+J (Next; Ctrl+J in the desktop app). 4. Open "Needs you · 6" in the top bar and click a row. 5. Click "Review" on a toast. 6. Click "Earlier tasks".
- **Expected:** Each one opens the waiting part (or the list of earlier tasks) in the centre, with its changes in the side.
- **Actual:** Nothing happens in any of the cases. No frame is sent, and `[aria-current]` stays on the same row. The handlers call `workspace.openSheet(...)` (the board's sheet), which the new window never draws, and `agents.history` is registered only by `Shell.svelte` and `Board.svelte`. The palette's "Go: Next thing that needs you" does nothing either. The only way that works is clicking the part rows in the list one at a time.
- **Why it matters for a lead:** "Next" and the Needs you list are how he works through ten results in a row. Without them he hunts through a 48-row list.
- **Suggested fix:** Map the sheet calls to centre and side in the new window (open the part, side on Changes). Register `agents.history` in ListShell. Add an e2e test that clicks each route in the list layout. Fix on main (783992c, 5f5166d), not re-verified. Overlaps NEW-1, NEW-2, KEY-2, ADHD-3.

### DEV-3 major: at Side width the diff is about 250 px wide, and at 1100 about 120 px, so it cannot be read

- **Area:** ui/src/side (with ui/src/review/ReviewTab, FilePane)
- **Steps:** 1. Open a part, then press "Changes 1" in the header. 2. Click NOTES.md. 3. Resize the window to 1100x700.
- **Expected:** A side that is too narrow for a file list plus a diff shows one of the two at a time, or opens Half by itself. Spec risk table: "1100 hides the side".
- **Actual:** At 1440 the side is about 450 px, split into a 180 px file list and a 250 px diff. The file name shows as "N.", the line as "+ Notes from …", and file names are cut in the middle ("f.ve_name_0.ts"), so all 37 files look the same. At 1100 the side stays open: the tab list wraps into a grey blob over two lines, the diff column is about 120 px wide with the arrows on top of the file name, the summary breaks words ("comman d ran."), and Keep wraps under Discard on the left. Meanwhile the centre keeps about 300 px of empty margin. Screenshot `senior-dev-side-diff-unreadable-1100.png`.
- **Why it matters for a lead:** Reading diffs is his job. At Side width, the place that opens by default, he can't read them, so every review costs an extra click on Half.
- **Suggested fix:** At Side width, show the file list or the diff, never both (a diff opens over the list with a back arrow). Hide the side, or open it as Half, below about 1200 px. Keep the decision bar on one line. Cut file names at the start of the path, not in the middle of the name.

### DEV-4 major: the parent of a split task says "Activity" in the header even when its parts have changes

- **Area:** ui/src/centre (TaskCentre.svelte, corner.ts)
- **Steps:** 1. Start a task that splits into 3 parts, wait until they are ready. 2. Open the parent.
- **Expected:** "Changes 3" at the top right, as the side's own Changes tab already counts (it shows "Changes 3").
- **Actual:** The header button says "Activity" and opens the Activity tab. `cornerButton(review.list.files.length, …)` counts only the parent session's files, while `side/model.ts` `changeCount` counts the parent plus its parts. Screenshot `senior-dev-parent-header-activity-parts-blob-1440.png`.
- **Why it matters for a lead:** From the header he decides whether there is anything to judge. Here it says "nothing changed" about the tasks that changed the most.
- **Suggested fix:** Feed the corner button the count from `side/model.ts` (`changeCount(task, inbox.items)` with the parts). (small)

### DEV-5 major: with 10+ tasks the list shows 4 rows per task, so 5 tasks fit on screen and rows carry no extra information

- **Area:** ui/src/list (groups.ts, Row.svelte)
- **Steps:** 1. Start 12 tasks (each splits into docs, tests, lint). 2. Look at the list at 1440x900 and at 1100x700.
- **Expected:** Spec J3: 25 tasks fit or scroll without rows moving. A split task shows only the parts that wait plus "N more parts". With all parts waiting the same way, one line per task is enough ("3 parts ready").
- **Actual:** 51 buttons in the list (the list body is 1848 px tall in a 700 px viewport). At 1440x900, 5 tasks are visible. At 1100x700, 3 tasks are visible. Every part row says "docs / tests / lint · Ready", the same for every task. Titles are cut at about 24 characters ("Migrate the payment service..."), and a row has no tooltip with the full title. Screenshot `senior-dev-twelve-tasks-density-1440.png`.
- **Why it matters for a lead:** He runs 5 to 10 tasks at once. The list is his dashboard, and he has to scroll it to see half his work.
- **Suggested fix:** When every part of a task waits in the same state, fold them into one line on the parent ("3 parts ready for review"), and show the parts only for the selected task, or when their states differ. Add `title` with the full task title on rows. Optional: a compact density in Settings.

### DEV-6 major: part rows have identical names and no test ids, so automation cannot find "docs of task 2"

- **Area:** ui/src/list (Row.svelte)
- **Steps:** 1. Start 12 split tasks. 2. Take the accessibility tree of `navigation "Tasks"`.
- **Expected:** Stable, unique names or test ids for every row, for example "docs, part of Add rate limiting · Ready" and `data-testid="list-row-<session>"`.
- **Actual:** 12 buttons named exactly "docs Ready", 12 "tests Ready", 12 "lint Ready". The rows have no `data-testid`. The parent row name runs title and state words together ("Write release notes for the README Ready for review · waiting 1 min"). The Needs you popover has the same problem: three rows read "Ready for review Write release notes for the README" with no part name.
- **Why it matters for a lead:** He drives Ovra from scripts and agents (persona). Today a script can only pick parts by position, and that breaks as soon as the list moves.
- **Suggested fix:** Add `data-testid` with the session id on every row, plus an accessible name that includes the parent ("docs, part of …"). Name the part in Needs you rows. (small)

### DEV-7 major: the "One agent / my folder / research only" options stay on for later tasks, and folder and research tasks skip the Coordinator conversation

- **Area:** ui/src/coordinator (Box.svelte) and ui/src/home/new-task.svelte.ts
- **Steps:** 1. Options › "Work in my folder, not in a copy", start "Harsh data please". 2. Type the next task. 3. Options › "Research only", start a task. 4. Look at the Coordinator conversation.
- **Expected:** The menu is headed "For this task", so a choice applies to one task and the box goes back to the Coordinator default. Every task started from the box appears in the Coordinator conversation with "Started …" and "From your message".
- **Actual:** The choice stays on: the summary still reads "All of demo-app · Work in my folder · Claude" (then "Research only") for the next task. The next folder task is then blocked ("works in your folder. One task at a time works there.") instead of simply going to a copy. Folder and research tasks are sent with `agents.start` without `from_coordinator`. They never appear in the conversation, and their headers have no "From your message". One-agent tasks (`orchestration.start` with `solo: true, from_coordinator: true`) do appear.
- **Why it matters for a lead:** A sticky "work in my folder" is the one setting that writes straight into his checkout. He should not carry it into the next task without noticing. The conversation is also his log of what he asked for.
- **Suggested fix:** Reset `how` to the default after a successful start (or rename the caption if it is meant to stay, and show it more strongly than the grey summary). Send `from_coordinator` for folder and research tasks, or add their lines to the thread in the core.

### DEV-8 major: Stop shows "Stopped", the toast says "is done", and the agent's last words disappear

- **Area:** ui/src/centre (TaskCentre, header) and ui/src/notify; task/Conversation
- **Steps:** 1. With Options › "One agent", start "Stream the logs while the tests run" (the fake agent streams until interrupted). 2. Open it: "Working", Stop in the header, "Reading the code first, then I will run the tests" in the conversation. 3. Press Stop.
- **Expected:** The tooltip "Stops this step; you can reply" holds. The task says it was stopped, keeps what the agent had written, and waits for a reply. No toast claims it finished.
- **Actual:** The header and row say "Stopped". A toast says "Stream the logs while the tests run is done." The partial assistant text is gone from the conversation (only "You: …" is left). A research task that finished by itself also shows "Stopped" with an "is done" toast, so stopped and finished look the same in the list.
- **Why it matters for a lead:** He stops agents that go off track and needs to see where they were. He also needs the list to tell "it finished" apart from "I killed it".
- **Suggested fix:** Keep partial text in the transcript when interrupted (mark it "stopped here"). Use "Stopped by you" vs "Done" (or "Answered" for research) consistently in row, header and toast. Don't toast "done" after the person's own Stop.

### DEV-9 major: toasts cover the decision bar's Keep at 1100 and the task header at every size

- **Area:** ui/src/notify (placement), ui/src/shell
- **Steps:** 1. Start a few tasks. 2. Open a part at 1100x700 with the side open.
- **Expected:** Notifications never cover the dock or the header that has the next action.
- **Actual:** "Also bump the version: 3 changes to review" sits on top of "Keep changes" (only "Keep c" shows). At 1440 the toasts stack over the Coordinator header and conversation. A command approval toast wraps to 6 lines. A toast appears again every time a review count changes. Screenshot `senior-dev-toast-covers-keep-1100-dark.png`. Overlaps A11Y-6, ADHD-6, NEW-7.
- **Why it matters for a lead:** He decides fast, by pointer or keyboard. A toast over Keep either blocks the click or takes it.
- **Suggested fix:** Place toasts in the bottom-left over the list (or the top bar), never over `main`'s dock. Cap at 2 lines. Group repeats per task ("3 changes to review" updates in place).

### DEV-10 minor: the palette has no tasks and few power commands; editor commands that do nothing here crowd it

- **Area:** ui/src/palette (with the commands each area registers)
- **Steps:** 1. Ctrl+K. 2. Type "rate" (the start of a running task's title). 3. Type "keep", "discard", "next", "task".
- **Expected:** Tasks can be found by title and opened. Keep, Discard, Ask for changes, Stop, Next, Earlier tasks, and "Open Changes/Files/Terminal" are there for the open task.
- **Actual:** "rate" finds two files and "Format document". "discard" and "task" find nothing. "keep" offers "Editor Keep tab". "next" offers "Editor Next tab" first (Enter runs it, and nothing visible happens), then "Next thing that needs you" (which does nothing, DEV-2). The empty palette suggests only "Tell the Coordinator". Overlaps KEY-10.
- **Why it matters for a lead:** The palette is his fast path across ten tasks. Today it is a file finder with commands left over from the classic window.
- **Suggested fix:** Register a "Tasks" source (titles, part names, state) in the list layout. Register Discard, Ask for changes, Stop and Earlier tasks as commands. Hide the Editor category when no editor is open.

### DEV-11 minor: Keep unlocks once the side is open on the summary, even at "0 of 37 read"

- **Area:** ui/src/review (DecisionBar.svelte, open-review `shown`)
- **Steps:** 1. Have a task change 37 files. 2. Press "Changes 37" in the header and don't open any file.
- **Expected:** Spec: Keep only after the changes were on screen, and for big changes the read count. For 37 files, Keep says how much was read and stays the second choice until at least the files' diffs were shown.
- **Actual:** "Keep changes Ctrl+Shift+K" is the primary button right away, with "0 of 37 read" in grey beside it. In the parent's side, seeing a part's summary also unlocks that part's Keep before its diff was ever shown.
- **Why it matters for a lead:** He is fine with fast Keeps, but the gate is meant for agents' big changes. As built it is a speed bump that guards nothing.
- **Suggested fix:** For big changes, count "shown" only once a diff (not the summary) was on screen. Keep the read count inside the Keep button ("Keep 1 of 37 read").

### DEV-12 minor: one part has three names, and the parent dock picks the last part first

- **Area:** ui/src/centre, ui/src/side, ui/src/task/Footer.svelte
- **Steps:** 1. Open the "docs" part of a split task. 2. Open its parent's side, Changes tab.
- **Expected:** One short name everywhere, and the parent offers the parts in list order (docs, tests, lint).
- **Actual:** The row says "docs". The header says "Write the docs notes." with "Part of “ Write release notes for ... ”" (stray spaced quotes, cut off with 400 px free). The side's part chips say "docs · Write release notes for the README" and wrap into a three-line grey pill that overflows the side. The dock says "Review lint" (the last part) while the list starts with docs. After Keep and then Undo on lint, the parent's conversation still says "You kept lint".
- **Why it matters for a lead:** He matches parts across list, header and side at a glance. Different names and orders slow every check.
- **Suggested fix:** Use the part name ("docs") with the parent as context in all three places. Order `box.reviews` like the list. Write "You undid keeping lint" in the parent's log. Lay the part chips out as a scrolling row. (small for the order and the quotes)

### DEV-13 minor: three different "waiting" times for the same task

- **Area:** ui/src/home/cards.ts (used by ui/src/list), kit/time.ts, needs/rows.ts
- **Steps:** 1. Start a task. 2. Within a few seconds compare the list row, the task header and the Needs you popover.
- **Expected:** One wording, and "under 1 min" when that is the truth.
- **Actual:** List: "waiting 1 min" (from `duration()` with `Math.max(1, …)`). Header: "waiting under 1 min". Popover: "waiting under a minute". With 12 tasks, every row reads "waiting 1 min", so he can't see which one waited longest. Confirms the starter note (NEW-9).
- **Why it matters for a lead:** Waiting time is how he picks what to review first.
- **Suggested fix:** Use `kit/time.ts` in `cards.ts` `sinceText` and in `needs/rows.ts`. (small)

### DEV-14 minor: "Needs you · 36" at the top, "Needs you · 12" in the list

- **Area:** ui/src/shell (TopBar) and ui/src/needs
- **Steps:** Start 12 split tasks.
- **Expected:** One count of things that need him, the same in both places, or two counts with different labels.
- **Actual:** The top bar counts parts (36), the list counts tasks (12), and both are labelled "Needs you". Confirms the starter note (NEW-6, ADHD-7, A11Y-3).
- **Why it matters for a lead:** He reads the top count as his backlog. Off by a factor of three, it is noise.
- **Suggested fix:** Count tasks in both places, or label the top one "36 parts". (small)

### DEV-15 minor: the side's Files tab (task's copy) is a second, different review screen; Your project › Files shows the classic window's empty panel

- **Area:** ui/src/side (reusing ui/src/code TaskCode and CodeSheet)
- **Steps:** 1. Open a part, open the side, Files tab. 2. Switch to "Your project".
- **Expected:** Files shows the copy's file tree, and the person can open any file. Diffs live in Changes.
- **Actual:** Task's copy › Files shows a changed-file list with its own diff, "Previous change / Next change", "Open the whole …" (cut off) and a footer "A list to read. These changes reach your proj… · Open review": a second review screen next to Changes. Your project › Files shows a tree plus a cut-off panel with "New task Alt+N" and "Find a file Alt+P" from the classic window.
- **Why it matters for a lead:** Two review screens with different controls make him wonder which one counts for "read".
- **Suggested fix:** In the side, Files = the tree of the selected scope with a file viewer. Drop the classic empty-state panel there. Leave diffs to Changes.

### DEV-16 polish: small header and side layout slips

- **Area:** ui/src/side, ui/src/review
- **Steps:** Open a 37-file change at Side width. Open Full, then press Esc.
- **Expected:** Clean labels, one row of controls.
- **Actual:** "Summary0 of 37 read" (no space). The side's close "×" takes a row of its own under the segments, about 40 px. In Full, the back label reads "Half Esc", but one Esc goes back to Side.
- **Suggested fix:** Add a gap in the summary header. Move × onto the scope row. Name the back target correctly. (small)

## What worked well

- Half width is a good review place: file list with full paths, a wide diff, "Mark as read" turning into a ticked "Read", "1 of 37 read" in both the list and the dock, and Alt+Down to walk the files (`senior-dev-half-big-change-read-count-1440.png`). Full covers the list and works the same.
- Ctrl+Shift+K keeps from anywhere in the task, and Keep is followed by an Undo beside "Kept" in the header. Undo worked (`review.undo_keep`) and the part went back to Ready.
- Ask for changes is quick: a box opens, Enter sends `review.comment`, the agent reworks, and the part comes back Ready with the person's line in the conversation.
- The Alt+N quick box over a task starts work without leaving it, and the Coordinator row then says "1 new reply".
- Arrow keys walk the list (parent, parts, next task), and Enter opens.
- The folder blocker is clear and has a one-click "Open it" to the task that holds the folder.
- Warm state words have enough contrast: "Ready" is 5.9:1 on the list background at 12 px.
- The approval card for a 400-character command wraps inside its box. The table and code block in the harsh message stay in the column.

## Screenshots

In `/tmp/claude-0/ux/senior-dev/keep/`:

- `senior-dev-draft-wiped-second-task-1440.png`: DEV-1, "cache" left in the box after typing the tenth task.
- `senior-dev-side-diff-unreadable-1100.png`: DEV-3, the side at 1100 with a 120 px diff and Keep wrapped under Discard.
- `senior-dev-twelve-tasks-density-1440.png`: DEV-5, DEV-14, DEV-13, 12 tasks with 5 visible, "Needs you · 36" vs "· 12", every row "waiting 1 min".
- `senior-dev-parent-header-activity-parts-blob-1440.png`: DEV-4, DEV-12, the parent's header says "Activity" while the side says "Changes 3"; the part chips overflow as a pill.
- `senior-dev-toast-covers-keep-1100-dark.png`: DEV-9, a toast over Keep at 1100, dark.
- `senior-dev-half-big-change-read-count-1440.png`: what worked, Half with the read count on a 37-file change.
