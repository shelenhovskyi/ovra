# Nadia, the newcomer: concept C "new window"

Build: d94586a plus the local ListShell CSS fix, headless, fake agent,
Chromium 158.0.8127.36, 1280x800 (also 1440x900 and 1100x700, light and dark).
Scope: first run, the Coordinator page and row, the list (parts and states),
the task centre and its dock, the side's Changes tab, Keep / Discard / Undo,
Earlier tasks, Settings. Fixtures: `small` (seeded and unseeded), `empty`.

## Summary

Nadia gets from "Welcome to Ovra" to a running task in under a minute: the
first run is clear, path mistakes give kind messages, and the Coordinator page
says in plain words what it does. Then things go wrong. Earlier tasks does
nothing. The parent task's only button ("Review lint") opens nothing and then
quietly breaks "Show changes" on every part, so Keep cannot be reached. Discard
asks "This cannot be undone" and then says "Undo is beside Discarded", but there
is no Undo. On top of that, the split-task screens use words she has never met
("worker", "subtask", "Bring in project changes", "No sandbox", "Ask first"
next to "Edit files"). The look is calm and readable, but a split task does not
yet make sense to a beginner, and the one-click "act, then Undo" promise does
not hold for Discard.

## Findings

### NEW-1 blocker: "Review <part>" on a split task does nothing, then "Show changes" stops working everywhere

- **Area:** ui/src/task (`Footer.svelte`, `parts-review` box), seen through ui/src/centre
- **Steps:** 1. Coordinator box: "Fix the typo in the README title", Enter.
  2. When the row says "Ready for review", click the task row (the parent).
  3. In the dock, click "Review lint". 4. Click the part "docs" in the list.
  5. Click "Show changes".
- **Expected:** step 3 opens the part "lint" with its changes. Step 5 opens the
  side's Changes tab, and "Keep changes" appears.
- **Actual:** step 3 changes nothing on screen. Step 5 also changes nothing: no
  `aside`, no Keep button (measured: `aside` count 0, Keep visible false; in a
  fresh session the same click gives `aside` 1 and Keep true). Every part stays
  like this until the page is reloaded, so Nadia cannot keep anything. Cause:
  the button calls the old `workspace.openSheet({kind:"task", tab:"review", part})`,
  which sets `place.sheet`. That sheet is never drawn in the new window. After
  that, `DecisionBar.showChanges()` (rendered from the Footer without `onshow`)
  sees `sheet.kind === "task"` and calls `openSheet` again instead of
  `setSide`. (newcomer-show-changes-dead-after-review-part-1280-light.png)
- **Why it matters for Nadia:** "Review lint" is the biggest button on the
  first screen of her task. She clicks it, nothing happens, and from then on
  the review flow is dead. She gives up.
- **Suggested fix:** in the new window, make the parts-review button
  `workspace.openTask(part)` plus `setSide({open:true, tab:"changes"})`, and
  pass an `onshow` that opens the side to the DecisionBar in Footer, or drop the
  `place.sheet` branch when the list shell is mounted. Add an e2e step that
  clicks "Review <part>" and then Keep. (small)

### NEW-2 major: "Earlier tasks" in the list does nothing

- **Area:** ui/src/shell (`ListShell.svelte`), ui/src/list
- **Steps:** 1. Open demo-app in the new window. 2. Click "Earlier tasks" at the
  bottom of the list (with no tasks, or after keeping and discarding parts).
- **Expected:** the centre shows Earlier tasks, grouped by day, with search
  (spec section 3).
- **Actual:** nothing changes, and no `agents.history` request appears in
  session.log. `List.svelte` runs the command `agents.history`, but only the
  classic `Shell.svelte` and `home/Board.svelte` register it. `ListShell` does
  not. (newcomer-earlier-tasks-does-nothing-1440-light.png)
- **Why it matters for Nadia:** after Keep, the task is supposed to leave for
  "Earlier tasks". She clicks there to find it again, and a button that does
  nothing makes her think the app is broken.
- **Suggested fix:** register `agents.history` in ListShell to show the
  Earlier list in the centre (`home/past.svelte.ts` holds the model). Until then,
  hide the row rather than show a dead button.

### NEW-3 major: Discard asks "This cannot be undone", then says "Undo is beside Discarded", and there is no Undo

- **Area:** ui/src/review (`DecisionBar.svelte`, `decision.ts` result line, `UndoDecision.svelte`)
- **Steps:** 1. Open a part ("lint") that is Ready for review. 2. Click
  "Discard". 3. Read the line and click "Discard for good". 4. Look at the header.
- **Expected:** following the owner's rule, Discard acts at once and Undo takes
  it back. If it truly cannot be undone, the result line must not mention Undo.
- **Actual:** step 2 greys out Discard and shows "Discard removes the changes
  from its copy. This cannot be undone. [Discard for good]" with "Cancel" on a
  line of its own under it, while the toast covers "Keep" and half the bar
  (newcomer-discard-cannot-be-undone-1440-light.png). After step 3 the bar says
  "Discarded. Undo is beside “Discarded” at the top.", but the header shows only
  "Discarded" with no Undo button (`review-undo` not visible)
  (newcomer-discarded-says-undo-but-none-1440-light.png).
- **Why it matters for Nadia:** she reads messages literally. First she is
  told the action is final, then told she can undo it, then finds no Undo. She
  can no longer trust either message. The confirmation is also exactly the
  "Are you sure?" step the owner wants gone.
- **Suggested fix:** make the result line depend on `review.undoable`: say
  "Discarded." without the Undo sentence when nothing can be undone (small).
  Longer term (needs the owner / core): keep a discarded copy's snapshot for the
  session so Discard can act at once with Undo, like Keep.

### NEW-4 major: the parent of a split task is a wall of jargon with no clear next step

- **Area:** ui/src/centre (`TaskCentre.svelte`), ui/src/task (Conversation event lines), crates/core (the notice texts)
- **Steps:** 1. Start any task (the fake agent splits it into docs, tests,
  lint). 2. Click the task row.
- **Expected:** a short summary in her words: "Split into 3 parts. Each part
  has its own changes; review them one by one", and parts she can click.
- **Actual:** the conversation opens scrolled to the middle, with a bubble cut
  off at the top. The speaker is "Claude" here but "Coordinator" inside each part.
  The lines say "I will split this among three workers", "Used 2 tools", "Worker
  docs asked for review", "Started worker lint", and then one 6-line paragraph
  that repeats three times: "Workers docs and tests both changed NOTES.md. Only
  one version of each file can be kept without a conflict, and Ovra does not
  repeat this for the same workers" (it says it does not repeat, and repeats).
  Inside a part: "Leave these files to it unless your subtask needs them; the
  coordinator knows" (lower case, no full stop). The header has "Activity"
  where parts have "Changes 1". The dock box is "Message to Claude" / "Message
  the agent". (newcomer-parent-task-jargon-1280-light.png)
- **Why it matters for Nadia:** "worker", "subtask", "tools" and "conflict" are
  all new words, and the one useful fact (three parts each changed NOTES.md, so
  keeping more than one will clash) is buried. She cannot tell what to do.
- **Suggested fix:** use one name for the speaker (Coordinator) and the word
  "part" everywhere ("Started part lint", "Part docs is ready for review"). Group
  the overlap notices into one line: "3 parts changed NOTES.md; you can keep
  only one of them as is." Open the conversation at its end. Show "Changes N"
  on the parent too. The notice wording lives in the core, so it needs a core
  task.

### NEW-5 major: keeping a second part turns into "Bring in project changes" with no explanation in her terms

- **Area:** ui/src/review (`DecisionBar.svelte` clash branch)
- **Steps:** 1. Keep part "docs" (Show changes, Keep changes). 2. Open part
  "tests".
- **Expected:** "This part also changed NOTES.md, which you just kept from
  docs. Update this part first, then keep it", and a button named after what
  happens.
- **Actual:** the main button is "Bring in project changes", over the line
  "Bring in adds your project's newest changes to the agent's copy first.". Keep
  is gone. "Show changes" and "Ask for changes" sit on the right, and the
  primary button drops onto a second row at 1440 wide.
- **Why it matters for Nadia:** she does not know what "the agent's copy" is
  or why her project "has newest changes" (she only clicked Keep). The button
  does not say that it will change the part, so she does not dare to press it.
- **Suggested fix:** name the cause and the file: "NOTES.md changed in your
  project since this part started (you kept docs)". Name the button "Update
  this part", and keep the buttons on one row (Discard left, the rest right).

### NEW-6 major: the counts disagree: "Needs you · 3" at the top, "Needs you · 1" in the list, and three identical rows in the pill

- **Area:** ui/src/shell (`TopBar.svelte`), ui/src/needs, ui/src/list
- **Steps:** 1. Start one task. 2. When it is ready, compare the top-bar pill
  with the list header. 3. Click the pill.
- **Expected:** one number for one thing, and rows she can tell apart.
- **Actual:** the top bar says "Needs you · 3" (parts) and the list says
  "Needs you · 1" (tasks). The pill lists "Ready for review / Add a
  Contributing section to the README / 1 changed file" three times with the
  same title, because parts carry the parent's title, not "docs/tests/lint".
  On first run, before any project is open, the bar already shows "Needs you ·
  0", which only says "Nothing is waiting for you."
- **Why it matters for Nadia:** two different numbers make her think she
  missed two things, and three identical rows look like a bug.
- **Suggested fix:** count the same way in both places (tasks with "3 parts"
  in the row, or parts in both). In the pill, show the part name: "docs · Add a
  Contributing section…". Hide the pill while no project is open. (small for
  the label and hiding)

### NEW-7 minor: the notification toast covers the dock and the header, and stays about 7 s

- **Area:** ui/src/shell (notifications placement in ListShell)
- **Steps:** 1. Start a task from the Coordinator box. 2. Wait until it is
  ready. 3. Keep a part.
- **Expected:** a notice that never covers the buttons she has to press.
- **Actual:** "<title>: 3 changes to review · Review · ×" sits over the dock
  (Options, the access summary, and the Discard / Ask for changes buttons) at
  1280 and 1440. Another time it sits over the centre header, covering the
  title and the state. It stayed 6.8 s (measured), and every Keep or Discard
  brings it back with a new count. It also repeats what the list already shows,
  for a task she is looking at. (newcomer-first-task-toast-over-dock-1280-light.png,
  newcomer-discarded-says-undo-but-none-1440-light.png)
- **Why it matters for Nadia:** she moves the mouse to "Discard" or "Ask for
  changes" and hits the toast instead.
- **Suggested fix:** in the new window, put toasts in the bottom-right corner
  away from the dock, and do not raise "changes to review" for the task that is
  open in the centre. (small)

### NEW-8 minor: the access words do not match: "Ask first" on the task, "Edit files" on its parts and on "New tasks"

- **Area:** ui/src/access (chip words), ui/src/centre (header facts)
- **Steps:** 1. Start a task with "New tasks: Edit files" (the default). 2. Open
  the parent, then a part.
- **Expected:** the level she chose, or a clear note that the planner only
  reads.
- **Actual:** the parent's header says "Ask first · No sandbox", and the parts
  say "Edit files · No sandbox". The top bar and the Coordinator header both
  show "New tasks: Edit files", the same chip twice on one screen. "No sandbox"
  is in the warm warning colour on every task, without saying what it means
  until she opens the chip menu ("a fence the system puts around an agent").
- **Why it matters for Nadia:** she thinks her setting was ignored on the
  parent, and "No sandbox" in orange on everything looks like a constant error.
- **Suggested fix:** for the parent, say what it does ("Plans only" or "Reads
  only"). Show the "New tasks" chip in one place (keep the Coordinator header,
  drop it from the top bar). Give "No sandbox" a tooltip, or show it once in the
  chip menu instead of in every header. (small for the tooltip and dedup)

### NEW-9 minor: "waiting 1 min" a quarter second after the task started

- **Area:** ui/src/list (`Row.svelte` / status words in `cards.ts`)
- **Steps:** 1. Start a task. 2. Read the row as soon as it says Ready for review.
- **Expected:** "just now" or "waiting under a minute" (the Needs pill already
  says "waiting under a minute").
- **Actual:** the row said "Working · 1 min" 80 ms after Enter and "Ready for
  review · waiting 1 min" 237 ms after Enter (measured). The pill says "waiting
  under a minute" for the same item at the same moment.
- **Why it matters for Nadia:** the time is plainly wrong, so she stops
  believing the other numbers.
- **Suggested fix:** round down and use the pill's wording below 60 s ("just
  now" / "under a minute"). (small)

### NEW-10 minor: first run still talks about "the board", and Enter there does not start the task

- **Area:** ui/src/start (`FirstRun.svelte`), ui/src/settings (`ArchiveField.svelte`)
- **Steps:** 1. Fresh data folder, no projects. 2. Choose the folder (typed
  path with a trailing slash works). 3. Type a first task and press Enter.
- **Expected:** the same words and keys as the window she lands in. Enter
  starts the task, as in the Coordinator box ("Enter starts").
- **Actual:** step 3 inserts a new line; only Ctrl+Enter or the button
  starts the task. The secondary button is "Open the board without a task".
  There is no board any more, and she lands on the Coordinator. Settings ›
  Agents says "Finished tasks to keep on the board". A task started from the
  first run also never appears in the Coordinator conversation: she lands on a
  page with "These wait for you:" and no line saying it started her task.
- **Why it matters for Nadia:** "board" is a word she will never see again, and
  Enter does different things in two boxes that look the same.
- **Suggested fix:** rename it to "Open the project without a task" and "Finished
  tasks to keep in the list". Make Enter start the task (Shift+Enter for a new
  line), as in `coordinator/Box.svelte`. Start the first task through the
  Coordinator (`orchestration.start` with `from_coordinator`) so the
  conversation has her line and "Started …". (small for the words and Enter)

### NEW-11 minor: the side opens with three rows of controls she does not need

- **Area:** ui/src/side (`Side.svelte`)
- **Steps:** 1. Open a part and click "Show changes" (1440x900).
- **Expected:** the changed file and its diff.
- **Actual:** the side shows three segmented rows (Changes, Files, Terminal,
  Preview, Activity / Task's copy, Your project / Side, Half, Full), a lone ×,
  then "Summary · 0 of 1 read", with "What was done / Checked" selected. The
  diff of NOTES.md is not on screen, yet "Keep changes" is already on (and the
  count still says "0 of 1 read" when she keeps).
- **Why it matters for Nadia:** she is asked to approve changes, but she has
  not seen them. "Task's copy / Your project" and "Side / Half / Full" are
  power features the owner wants tucked away.
- **Suggested fix:** with one changed file, open that file's diff directly.
  Move the scope and width controls into a "…" menu. Keep the five tabs.

### NEW-12 polish: the "Part of" link shows stray, spaced quote marks

- **Area:** ui/src/centre (`TaskCentre.svelte`, line with `Part of “<span>`)
- **Steps:** open any part.
- **Expected:** Part of “Fix the typo in the README title”.
- **Actual:** "Part of “ Fix the typo in the REA… ”": the quotes sit apart
  from the clipped title, with a gap on each side. Part titles are "Write the
  docs notes." in the header but "docs" in the list.
- **Why it matters for Nadia:** it looks broken, and she cannot match the
  header to the row she clicked.
- **Suggested fix:** put the quotes inside the clipped span (or drop them), and
  show the list name in the header as a small label: "docs · Write the docs
  notes." (small)

## What worked well

- First run: three numbered steps and an honest billing line ("Usage is billed
  to your own account. Ovra adds no bill of its own."). Path mistakes give kind
  messages: a relative path ("Use the full path to a folder, for example
  /home/you/my-app."), a file ("Choose the folder itself, not a file in it"), a
  missing `~/…` folder, and a trailing slash is accepted.
- The Coordinator's first message explains the model in one paragraph, and
  "separate copy" is in bold. An empty Enter does nothing, without an error.
- The quick box (Alt+N) explains itself: "You stay where you are; its answer
  waits in the Coordinator. Enter starts. Esc closes this box and keeps the
  draft."
- Keep then Undo works and is quick. "Kept. Undo is beside “Kept” at the top."
  tells her where to look, and Undo put the part back to Ready for review.
- Keep stays off until the changes were opened, and the line says why: "Look
  at the changes first: 1 file. Then you can keep them."
- Text contrast is good in both themes. The smallest warm text is 5.9:1 light
  and 9.2:1 dark, and the grey hints are 5.9:1 / 7.0:1.
- The access menu explains each level in one plain sentence.

## Screenshots

In `/tmp/claude-0/ux/newcomer/keep/`:

- `newcomer-show-changes-dead-after-review-part-1280-light.png` (NEW-1)
- `newcomer-earlier-tasks-does-nothing-1440-light.png` (NEW-2)
- `newcomer-discard-cannot-be-undone-1440-light.png` (NEW-3, NEW-7)
- `newcomer-discarded-says-undo-but-none-1440-light.png` (NEW-3, NEW-7)
- `newcomer-parent-task-jargon-1280-light.png` (NEW-4, NEW-8)
- `newcomer-first-task-toast-over-dock-1280-light.png` (NEW-6, NEW-7, NEW-10)
