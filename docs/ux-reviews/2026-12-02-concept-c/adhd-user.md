# Marta, the developer with ADHD: concept C "new window"

Build: d94586a plus the local ListShell CSS fix, headless, scripted fake agent,
Chromium 158.0.8127.36, 1280x800 (also 1440x900 and 1100x700, light and dark).
Scope: the Coordinator page, its box and the `Alt+N` quick box, the list (groups,
parts, row order), the task centre and dock, the decision bar, Undo, archive,
the top bar's Needs you button, notifications. Fixtures: `small` (seeded).

## Summary

Marta can start three or four tasks in seconds, and after a break the
Coordinator page's "These wait for you" list (with "While you were away (40
minutes).") is the right first screen. Deciding is where it falls apart. A
second task typed straight after Enter is cut or lost. A half-typed reply
follows her to the next task and is sent to the wrong agent. Every shortcut to
"what needs me" outside the list (toast "Review", the Needs you popover,
`Alt+J`, the parent's "Review lint") opens nothing. A three-part task takes 11
clicks to decide. Rows jump while she works, toasts pile up over the header and
the decision bar, and Discard and Archive break the "act now, Undo later"
promise. The look is calm, but the data-loss bugs and the dead buttons would
make her stop trusting the window within one session.

## Findings

### ADHD-1 blocker: typing the next task right after Enter cuts it or drops it

- **Area:** ui/src/coordinator (the box's start in `home/new-task.svelte.ts`, `Composer.start`)
- **Steps:** 1. On the Coordinator page, type "Fix the login redirect bug" and
  press Enter. 2. Start typing "Write release notes" at once (60 ms per key).
  3. Press Enter. 4. Variant: type two tasks back to back, each followed by
  Enter, with no pause.
- **Expected:** Each task starts with exactly the words she typed. A second
  Enter while the first is still starting is queued, or the text stays in the
  box.
- **Actual:** The box shows "ease notes": the first 9 characters are wiped
  when the first start returns (`this.text = ""` after `await this.begin`).
  Enter starts a task called "ease notes". In the variant the second Enter
  lands while `busy`, so `canStart` is false and nothing happens. The text is
  then wiped and the task "Rename utils" is gone with no trace. Log:
  `orchestration.start` prompts were "Fix the login redirect bug", "ease
  notes", "Add tests for the date parser"; "Rename utils" was never sent.
  Under a fake clock the first letter was eaten the same way ("rite release
  notes for the README"). Screenshot `adhd-fast-second-task-cut-1280-light.png`.
- **Why it matters for Marta:** Firing off three or four tasks in a row is her
  whole way of working. She does not re-read what she typed, so she finds a
  task with a broken title, or a missing one, much later.
- **Suggested fix:** In `Composer.start`, clear only the text that was sent:
  `if (this.text.trim() === body) this.text = ""`, else strip the leading
  `body`. On Enter while `busy`, keep the text and start it when the current
  start returns, or at least keep it in the box with a "Starting the last
  one..." hint. Add a unit test that types during a pending start. (small)

### ADHD-2 blocker: a half-typed reply follows her to the next task and is sent to the wrong agent

- **Area:** ui/src/centre (`TaskCentre.svelte` is not keyed by session; `OpenTask.reply` is one field)
- **Steps:** 1. Open task "Fix the login redirect bug". 2. Type "Please also
  undo the CSS change" in "Message the agent". 3. Click task "Add tests for the
  date parser" in the list. 4. Press Enter.
- **Expected:** Each task keeps its own draft. "Add tests" shows an empty box,
  and going back to "Fix the login" shows her text.
- **Actual:** "Add tests" shows the same text with Send enabled. Enter sends it
  there: `agents.send {"session":"s9","text":"Please also undo the CSS change"}`,
  where s9 is the "Add tests" task. The same happens with "Write release
  notes". Screenshot `adhd-reply-sent-to-wrong-task-1440-dark.png`.
- **Why it matters for Marta:** She switches mid-sentence all the time. Here a
  switch turns into an instruction to the wrong agent, and she will not notice
  until that agent acts on it.
- **Suggested fix:** Key the centre on the session (`{#key workspace.selected}
  <TaskCentre .../>{/key}` in `ListShell.svelte`) and keep replies in a
  per-session map, for example a `SvelteMap<SessionId, string>` beside
  `contextDrafts`, so a draft survives the switch and stays with its task. Add
  a test that switches tasks with a draft. (small for the key; the map is a
  little more)

### ADHD-3 major: every "go to what needs me" shortcut outside the list opens nothing

- **Area:** ui/src/needs (`openNeed` / `showNeed` in `walk.svelte.ts`), used by ui/src/shell (top bar), ui/src/task (`Footer.svelte` "parts-review"), the notifications
- **Steps:** 1. Start two tasks and wait until they are "Ready for review".
  2. Click "Review" on a toast. 3. Click "Needs you · 6" in the top bar, then
  the first row. 4. Press `Alt+J` (Next). 5. Open the parent task and click
  its only primary button, "Review lint".
- **Expected:** Each one opens the task or part that waits, in the centre.
- **Actual:** None of them change the centre. All four call
  `workspace.openSheet(...)`, the board's sheet, which the new window does not
  draw. `Alt+J` only moves focus to the list row. After "Review lint" has set
  the hidden sheet, the part's "Show changes" also opens the hidden sheet
  instead of the side (`DecisionBar.showChanges` checks `place.sheet` first),
  so Keep never appears. In one run Marta was stuck until she reloaded.
  Screenshot `adhd-needs-popover-duplicates-dead-rows-1280-light.png`.
- **Why it matters for Marta:** These are the "one next action" buttons. When
  the obvious button does nothing she loses the thread and goes off to do
  something else.
- **Suggested fix:** In the new window make `openNeed` call
  `workspace.openTask(need.session)` (the part) and, for reviews,
  `workspace.setSide({ open: true, tab: "changes", scope: "task" })`. Make the
  parts-review button open the part (`workspace.openTask(first)`) rather than
  the sheet. Drop the `place.sheet` branch in `showChanges` when the list shell
  is mounted. Add one e2e test per entry point.

### ADHD-4 major: deciding one split task takes 11 clicks, one part at a time

- **Area:** ui/src/review, ui/src/centre, ui/src/list
- **Steps:** 1. After a break, click a "Review" row in "These wait for you"
  (click 1). 2. The parent opens; its "Review lint" is dead (ADHD-3), so click
  part "docs" in the list, then "Show changes", then "Keep changes". 3. Repeat
  for "tests" (Discard, then "Discard for good") and "lint" ("Show changes",
  "Keep anyway").
- **Expected:** One task the person asked for is one decision: one page with
  all of its changes, one Keep (with the parts listed), Undo.
- **Actual:** 11 clicks. Each part has its own Show changes, its own Keep and
  its own toast. A task the person never named ("Write the lint notes.") fills
  the header. With four tasks the list shows 16 rows (every part is "Ready",
  so none fold), and at 1280x800 the fourth task's parts drop below the fold.
- **Why it matters for Marta:** She wants to decide in seconds and leave.
  Twelve near-identical "Ready" rows and three passes per task are the kind of
  chore she puts off.
- **Suggested fix:** When every part is ready, fold them under the parent as
  one "3 parts ready" row, and let the parent's dock show one decision bar for
  all parts: Changes grouped by part, Keep all, per-part Discard inside the
  side. This is a UX decision for the owner. A smaller first step: the parent's
  primary button opens the first waiting part with the side on Changes, and
  after a decision a "Next part" button takes her to the next one.

### ADHD-5 major: the decided task jumps to the bottom of the list while she is still in it

- **Area:** ui/src/list (`groups.ts` `arrange`, `List.svelte` `held`)
- **Steps:** 1. Three tasks are "Ready for review". 2. Decide the parts of
  "Fix the login redirect bug" from the centre, with the pointer in the centre
  and not over the list. 3. Keep the last part.
- **Expected:** "A decided task stays where it is until the person leaves it."
  Rows keep their place while agents run.
- **Actual:** As soon as the last part is kept, the task and its parts move
  from y=152 to y=494 under "Other tasks", and the two other tasks slide up
  150 px. The selected row is now at the bottom. While tasks were starting,
  rows moved every few hundred ms with the pointer outside the list. For
  example "Write release notes" went y=276 → 344 → 302, and the group header
  flipped from "Nothing needs you" to "Needs you · 1" to "Needs you · 2".
  Rows are held only while the pointer or focus is inside the list.
  Screenshot `adhd-decided-task-jumps-to-bottom-1280-light.png`.
- **Why it matters for Marta:** She keeps her place by where things are on
  screen. A row that leaves under her eyes makes her search again, and that
  search is when she gets distracted.
- **Suggested fix:** Also hold the arrangement while the selected task (or a
  part of it) has just been decided. Release it only when `workspace.selected`
  changes to something else, as the centre already does with "settle in
  place". New rows join their group's end, so known rows do not move. (small)

### ADHD-6 major: toasts pile up over the header, the decision bar and the message box

- **Area:** ui/src/notify (mounted by ui/src/shell `ListShell.svelte`)
- **Steps:** 1. Start four tasks in a row. 2. Watch the centre for 6 s.
  3. Keep a part of one of them.
- **Expected:** At most one quiet notice, never about the task on screen, and
  never over the place she is about to click. The list's warm group already
  says it.
- **Actual:** Four toasts ("...: 3 changes to review", each with Review and
  close) stack over the Coordinator header and conversation for about 4 to
  6 s. After Keep, "Fix the login redirect bug: 2 changes to review" appears
  over the side's tabs, about the task she is in. Another toast sits next to
  "Keep changes" at the bottom, and "Task: ... is done." covers the "Message
  the agent" box. The toast's Review button does nothing (ADHD-3).
  Screenshot `adhd-four-tasks-toasts-and-counts-1280-light.png`.
- **Why it matters for Marta:** Each toast pulls her eyes away from the one
  thing she was deciding, and none of them gives her anything the list does
  not already say.
- **Suggested fix:** In the new window, do not toast "ready for review" or
  "done" for the open project while the window is focused; the list row and
  the Coordinator's waiting list carry it. Merge the rest into one toast ("3
  tasks ready"). Keep toasts off the centre's header and dock: place them in
  the bottom-left over the list foot.

### ADHD-7 major: "Needs you · 12" in the top bar, "Needs you · 4" in the list, with duplicate rows

- **Area:** ui/src/shell (`TopBar.svelte`), ui/src/needs (`NeedsButton.svelte`)
- **Steps:** 1. Start four tasks and wait until they are ready. 2. Compare the
  top bar and the list. 3. Open the top bar's popover.
- **Expected:** One number, the same everywhere: the tasks that wait (4).
- **Actual:** Top bar "Needs you · 12" (one per part), list "Needs you · 4",
  Coordinator page 4 rows. The popover lists "Ready for review · Fix the
  login redirect bug" three times with the same title and no part name. It
  also says "waiting under a minute" while the rows say "waiting 1 min". The
  starter's "3 vs 1" is confirmed, and it grows with each task.
- **Why it matters for Marta:** She reads the number, not the list. "12" says
  "too much, later", and it never matches what she sees.
- **Suggested fix:** Count by lead (`waits()` in `coordinator/waits.ts`
  already groups by `need.lead`) for the top bar too. In the popover, group
  the rows per task with the part names, or drop the top-bar button in the
  new window, since the list's warm group is the same thing. (small for the
  count)

### ADHD-8 major: a half-typed message does not survive a reload

- **Area:** ui/src/coordinator (`dock.svelte.ts` / `Composer.text`), ui/src/centre (task reply)
- **Steps:** 1. Type "Refactor the payment" in the Coordinator box; the row
  says "Draft kept". 2. Type "also check the edge case where" in a task's box.
  3. Reload the page (or the app restarts).
- **Expected:** Both drafts are back, and the row still says "Draft kept".
- **Actual:** Both boxes are empty and the row says "Tell it what to do".
  Switching tasks and the `Alt+N` box do keep the Coordinator draft: the quick
  box shows the same text, and Esc keeps it.
- **Why it matters for Marta:** She leaves mid-sentence. "Draft kept" in the
  row promises something a reload does not keep.
- **Suggested fix:** Save the Coordinator draft per project and each task's
  reply per session in `localStorage` (debounced), as `editor/drafts.svelte.ts`
  already does for files. Clear it on send. (small for the Coordinator box)

### ADHD-9 major: Discard and Archive break "act now, Undo later"

- **Area:** ui/src/review (`DecisionBar.svelte`, `decision.ts`), ui/src/task (`TaskMore.svelte`)
- **Steps:** 1. Open part "tests", click "Show changes", then "Discard". 2.
  Click "Discard for good". 3. On a finished parent task, choose More >
  Archive.
- **Expected:** Discard acts at once, and an Undo says where the work went.
  Archive acts at once with "Archived. In Earlier tasks. Undo".
- **Actual:** Discard first asks "Discard for good / Cancel" in the middle of
  the bar. Then it says "Discarded. Undo is beside “Discarded” at the top.",
  but there is no Undo there (`review-undo` is absent). Archive moves her to
  the Coordinator page with no line at all and no Undo; the task is gone from
  the list. Keep works well: "Kept. Undo is beside “Kept” at the top.", and
  Undo restores the part and the count.
  Screenshot `adhd-discard-promises-missing-undo-1280-light.png`.
- **Why it matters for Marta:** She clicks fast and fixes mistakes after. A
  confirmation breaks her flow, and an Undo that is promised but missing, or a
  task that just disappears, makes her afraid to click at all.
- **Suggested fix:** Word the result line from `review.undoable` ("Discarded.
  The copy is deleted." when nothing can be undone) (small). Longer term:
  keep a discarded copy's branch for a grace period so Discard can be undone
  without asking (crates/worktree, owner decision). For Archive, show a
  result line with Undo (`agents.unarchive`, or bring it back from Earlier
  tasks) and say "Moved to Earlier tasks".

### ADHD-10 minor: state words lie in the first seconds and after a decision

- **Area:** ui/src/list (`home/cards.ts` `sinceText`), ui/src/centre (`TaskState`)
- **Steps:** 1. Start a task and watch its row. 2. Decide all parts of a
  split task, then open the parent.
- **Expected:** "Working · just now", then "Ready for review · just now". The
  parent says "Kept" (or "Done") like its row.
- **Actual:** "Working · 1 min" 50 ms after the start, then "Ready for review
  · waiting 1 min" about 1 s later. The row flashes "New task" and then
  "Stopped" for about 150 ms before "Ready for review". After the decisions,
  the parent's row says "Kept" but its header says "Stopped".
- **Why it matters for Marta:** She trusts one word. "1 min" makes her think
  she has already been away, and "Stopped" makes her think something broke.
- **Suggested fix:** Show "just now" under 60 s (round down, not up). Do not
  show a coordinator's own "stopped" while its parts are in review. Make the
  header use the row's word (`cards.ts`) for a parent. (small)

### ADHD-11 minor: warm colour is spent on things that do not need her

- **Area:** ui/src/access (`AccessChip`), ui/src/shell (`TopBar.svelte`), ui/src/coordinator (`Page.svelte` header)
- **Steps:** 1. Open any task. 2. Look at the header and the top bar.
- **Expected:** Warm means "needs you", and nothing else on screen is warm.
- **Actual:** "· No sandbox" is in the same amber as "Ready for review" in
  every task header. "New tasks: Edit files" appears twice, in the top bar and
  in the Coordinator header. The parent says "Ask first" and its parts say
  "Edit files", side by side. On the come-back screen 9 warm text elements
  compete: the group, 2 task states, 4 "Ready" part labels and 2 Coordinator
  rows.
- **Why it matters for Marta:** Too many warm things means none of them stands
  out, and she has to read again.
- **Suggested fix:** Draw "No sandbox" in `--text-2` with its icon. Show the
  new-task access only in the Coordinator header (drop it from the top bar in
  the new window). Leave part labels neutral when the parent row is already
  warm. (small)

### ADHD-12 minor: the Coordinator row's status flickers while she types

- **Area:** ui/src/coordinator (`QuickBox.svelte` draft effect, `thread.svelte.ts` `rowStatus`)
- **Steps:** 1. Type a task in the Coordinator box and press Enter, four times.
- **Expected:** The row's line stays quiet while she is on the Coordinator page.
- **Actual:** The line flips "Draft kept" → "Tell it what to do" → "Draft
  kept" with every task, which is movement in the corner of her eye.
- **Why it matters for Marta:** Any movement she did not cause pulls her
  attention.
- **Suggested fix:** Say "Draft kept" only when the Coordinator page is not on
  screen (`threads.onScreen !== project`). (small)

### ADHD-13 polish: after a reload, focus is on the page body and the first Tab lands on the project switcher

- **Area:** ui/src/shell
- **Steps:** 1. Reload. 2. Press Tab.
- **Expected:** Focus starts in the Coordinator box, the one place to type, or
  on the first waiting row.
- **Actual:** `document.activeElement` is `<body>`, and the first Tab goes to
  "demo-app" (the project switcher).
- **Why it matters for Marta:** One more step before she can act.
- **Suggested fix:** Focus the Coordinator dock when the window opens on the
  Coordinator page. (small)

## What worked well

- After a break, the Coordinator page ends with "While you were away (40
  minutes). These wait for you:" and one "Review" per task, in her own words
  (the task titles are her messages). One click from opening the window to
  the task.
- The `Alt+N` quick box and the Coordinator dock share one draft. Esc keeps
  it, the row says "Draft kept", and focus returns to where she was.
- Keep acts at once with no confirmation, the result line says where Undo is,
  and Undo restores the part, its row and the count in one click.
- While the pointer or keyboard is in the list, rows really do stay put.
- Starting a task takes 100 to 400 ms and leaves the focus in the box, ready
  for the next one (once ADHD-1 is fixed).

## Screenshots

In `/tmp/claude-0/ux/adhd-user/keep/`:

- `adhd-fast-second-task-cut-1280-light.png` - ADHD-1: the task "ease notes"
  started from a cut second message.
- `adhd-reply-sent-to-wrong-task-1440-dark.png` - ADHD-2: a reply typed in
  "Fix the login" sent to "Add tests for the date parser".
- `adhd-needs-popover-duplicates-dead-rows-1280-light.png` - ADHD-3 and
  ADHD-7: "Needs you · 6" against "· 2", three identical rows, none of which open.
- `adhd-decided-task-jumps-to-bottom-1280-light.png` - ADHD-5 and ADHD-6: the
  decided task moved to the bottom, with a "done" toast.
- `adhd-discard-promises-missing-undo-1280-light.png` - ADHD-9: "Undo is
  beside Discarded" with no Undo, and a toast over the side's tabs.
- `adhd-four-tasks-toasts-and-counts-1280-light.png` - ADHD-6 and ADHD-7:
  four stacked toasts over the Coordinator, "Needs you · 12" against "· 4".
