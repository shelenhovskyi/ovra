# Marta, the developer with ADHD: round 13 (2026-12-09)

Build: 919fa5d (dev), headless, Chromium (Playwright build), 1440x900 and 1280x800.
Scope: task list agent tree (item 1), side rail marks (2), message capsule and times (3),
Skip on question cards (4), "While you were away" (5); a glance at the plan offer (6).
Fixtures: `small`. Eleven scripted runs with the fake agent: "Write the notes",
"Plan and add Sign in with Apple", "Split the settings pages work", "Questions about
TestFlight" and "Broken ..." started together, breaks simulated with `page.clock` and a
hidden document. Screenshots in `/mnt/project-files/ovra/ux-round-13/adhd/`.

## Summary

Marta could hand off four tasks and come back to them, but she could not finish the
review the way the screen tells her to: the big blue "Look" on every Coordinator task
with several parts does nothing (a Svelte page error), and she only got through via the
Coordinator's tray. The new agent tree is the loudest change of the round: four tasks
put 13 agent rows and 17 identical blue check glyphs into the list, each new task
arrives unfolded, and the task row says "ready" twice (glyph and eye). "While you were
away" is a good idea that she will rarely see: it only appears if she left the window on
the Coordinator page, and when it does it repeats the line right above it; Skip is
quiet and instant but has no Undo. Calm parts held: no animation once tasks settle,
the list holds still under the pointer, drafts survive a break and a reload, and the
message capsule and "now" time stay out of sight until hovered.

## Findings

### ADHD-1 major: "Look" on a Coordinator task with parts does nothing; the page throws `each_key_duplicate`

- **Area:** ui/src/review (`LookSummary.svelte` line 74, `{#each summary.checks as check (check.command)}`; same key in `Summary.svelte` line 85)
- **Screen / window:** task page, 1440x900 and 1280x800.
- **Steps:** 1. Tell the Coordinator "Write the notes" (3 parts) or "Split the settings
  pages work" (8 parts). 2. Wait for "Ready to look at · 3 checks pass · 3 files".
  3. Open the task, press **Look**.
- **Expected:** the Look window opens with the parts' changes and Keep.
- **Actual:** nothing visible happens; the log has `pageerror
  https://svelte.dev/e/each_key_duplicate`, stack inside the summary's checks list
  (built `main-*.js`: `Y(t,21,()=>q(r).checks,e=>e.command, ...)`). Every part ran the
  same check command, so the key repeats. Reproduced in 4 runs, alone and with other
  tasks, with and without the side open (`adhd-1-look-does-nothing.png`). The only way
  through was the Coordinator tray's "Show changes · 3", which opens Changes in the
  side instead.
- **Why it matters for Marta:** the one bold button on the screen is dead. She presses
  it twice, decides the app is stuck, and leaves the decision for "later", which is how
  her tasks rot.
- **Suggested fix:** key the checks by index or by `session + command` (or merge equal
  commands into one row with a count) in both components; add a LookModal unit test
  with two parts that ran the same command. **Size:** small fix.

### ADHD-2 major: The agent tree fills the list: 13 agent rows, 17 identical glyphs for 4 decisions, and every new task arrives unfolded

- **Area:** ui/src/list (`branch.ts`, `AgentRows.svelte`, `agent-fold.svelte.ts`, `Row.svelte` fold)
- **Screen / window:** Coordinator page with the list, 1440x900 and 1280x800.
- **Steps:** 1. Start "Write the notes", "Plan and add Sign in with Apple", "Split the
  settings pages work", "Questions about TestFlight". 2. Look at the list. 3. Fold each
  task with its chevron. 4. Start one more 3-part task.
- **Expected:** the list says what needs her per task; parts show when one of them
  differs from its task (asks, failed) or when she asks to see them.
- **Actual:** 13 agent rows hang under 4 task rows; 17 status glyphs, 15 of them the
  same blue check, each part row read as "Ready for review", the same word as its task
  (`adhd-2-agent-branch-13-rows.png`; list text 142 words, 68 when folded). Part
  names are slugs cut mid-word ("customer-portal-notification-se..."). At 1440x900
  the list reaches y=654 of 892 with four tasks; a fifth Split task would scroll.
  Folding takes one press per task on a 14x16 px chevron inside the row button (a
  miss opens the task); the next task arrives unfolded again (0 -> 3 agent rows).
  Folded, the chevron points left, which reads as "back".
- **Why it matters for Marta:** she scans for one colour per task; here the colour
  repeats 15 times and the rows she must act on are spread over 600 px. Folding is
  housekeeping she has to repeat for every task.
- **Suggested fix (flow change):** A) show under a task only the parts whose state
  differs from the task's (the one that asks, failed or still works) and fold the rest
  into one quiet "8 parts" line; B) keep the full branch but make "Fold agents" one
  list-wide choice (default folded for tasks whose parts all share the task's state),
  with a right-pointing chevron when folded. **Size:** flow change.

### ADHD-3 major: "While you were away" does not appear when she left the window on a task page

- **Area:** ui/src/coordinator (`Page.svelte` lines 450-490: `leftAt` and the
  `visibilitychange` handler live in the Coordinator page; `greeted` is per mount)
- **Screen / window:** task page, then Coordinator page, 1440x900.
- **Steps:** 1. Start "Write the notes"; send "Broken deploy script". 2. Open the
  "Write the notes" task (as she does before leaving). 3. Hide the window; the Broken
  task fails 3 s later. 4. Come back 40 minutes later; open the Coordinator.
- **Expected:** "While you were away · 40 min" with the failed task, wherever she
  comes back, or at least on the Coordinator page.
- **Actual:** no away line on the task page (by design) and none on the Coordinator
  page either (`coordinator-away-line` count 0; log shows the failure report arriving
  while hidden). The Coordinator only shows the New line, then the plan offer
  (`adhd-3-no-away-after-task-page-break.png`). The same break taken on the
  Coordinator page shows the block (run 2).
- **Why it matters for Marta:** she leaves from wherever her last decision was, which
  is almost always a task page. The feature built for her break works only if she
  happened to be on one page when she got up.
- **Suggested fix:** track the hidden time in a shell-level store (the workspace or a
  small `away.svelte.ts`) and let the Coordinator page read it on mount; optionally
  show a one-line "While you were away · 40 min: 1 failed. Show" on the task page that
  opens the Coordinator. **Size:** small fix.

### ADHD-4 minor: When it shows, the away block repeats the line above it; the failed task is on screen five times, its reason only in a sticky toast

- **Area:** ui/src/coordinator (`Page.svelte` `awayLine`), ui/src/shell toasts
- **Screen / window:** Coordinator page, 1440x900.
- **Steps:** 1. On the Coordinator page start three tasks, then "Broken build on CI".
  2. Hide the window, come back 25 minutes later.
- **Expected:** one place that says "Broken build on CI failed: Claude's servers are
  busy" with one next action (Retry or Open).
- **Actual:** "Broken build on CI (!)" as the Started line, again 130 px lower in
  "While you were away · 25 min", in the list row, in the top bar's glyphs and in a toast
  over the foot of the list that still stands after a 40-minute fast-forward
  (`adhd-4-away-block-repeats.png`). The away block has no reason line; the toast has
  the reason. The tray's page for a failed task shows "Failed" with no button.
- **Why it matters for Marta:** five mentions read like five problems, and none of
  them offers the one press she needs.
- **Suggested fix (flow change):** A) fold the conversation's lines after New into the
  away block (one list, each with its outcome line and Retry/Open), and drop the toast
  when the window was hidden; B) keep the lines, but show the away block only for tasks
  whose line is not already between New and the end, and give the failed tray page a
  Retry. **Size:** flow change.

### ADHD-5 minor: After a break three counts disagree: "Needs you · 4", tray "1 of 3", title "(4)"

- **Area:** ui/src/coordinator (`Page.svelte` waits tray, `waits.ts`)
- **Screen / window:** Coordinator page, 1280x800 and 1440x900.
- **Steps:** Start "Write the notes", "Plan and add Sign in with Apple", "Questions
  about TestFlight", "Broken build on CI"; page through the tray with its arrow.
- **Expected:** the tray counts what Needs you counts, one page per task.
- **Actual:** "1 of 3": page 1 Write the notes, page 2 Broken, page 3 holds both Plan
  and Questions with "Send 3 answers". The tray shows one page at a time, so what
  needs her is behind two arrow presses, and the inner "Show changes · 3" adds a
  fourth number.
- **Why it matters for Marta:** the first thing she checks after a break is "how
  many"; two answers make her count by hand.
- **Suggested fix:** count tray pages per task (questions of two tasks are two pages)
  or label it "4 wait" with the questions page saying "2 tasks". **Size:** small fix.

### ADHD-6 minor: A ready task row says "ready" twice: the blue check glyph and an eye icon

- **Area:** ui/src/list (`Row.svelte` line 145, `row-eye`)
- **Screen / window:** task list, 1440x900.
- **Steps:** Start "Write the notes"; wait for Ready for review.
- **Expected:** one mark per state ("Say each thing once", glossary).
- **Actual:** glyph (Ready for review) plus a blue eye with tooltip "Ready to look at",
  in the accent colour, on every ready row, beside the chevron
  (`adhd-2-agent-branch-13-rows.png`).
- **Why it matters for Marta:** three marks in a row (glyph, eye, chevron) with two
  meaning the same thing; the eye pulls her eye most because it is the only icon in
  the row's text colour band.
- **Suggested fix:** drop the eye while the glyph says Ready for review; keep it only
  where it adds something (for example a kept row that still has an unseen look).
  **Size:** small fix.

### ADHD-7 minor: Skip acts at once with no Undo; in Needs you it sits in the same row as the answers

- **Area:** ui/src/needs (`NeedsList.svelte` line 178), ui/src/task (`AskCards.svelte`)
- **Screen / window:** task page and Needs you, 1440x900.
- **Steps:** 1. Start "Questions about TestFlight". 2. In the task, press Skip on the
  first card. 3. Open Needs you.
- **Expected:** the card goes, with "Skipped. Undo" for a few seconds (her persona file:
  undo after every reversible action).
- **Actual:** the card turns into a "Skipped" chip in her own bubble, the remaining
  card is renumbered 2 -> 1, no Undo (`undo=0`, no toast). In Needs you the row reads
  "Light only | Light and dark | Skip | Reply", Skip 13 px grey text right after the
  answers (`adhd-7-skip-among-answers.png`). In the task, Skip sits on the question's
  title line, apart from the answers: better.
- **Why it matters for Marta:** she clicks fast and from the dropdown; a slip onto
  Skip tells the agent the question no longer matters, and nothing lets her take it
  back.
- **Suggested fix:** an Undo toast after Skip (until the asker has acted on it), and in
  Needs you move Skip to the row's end after Reply, or onto the title line as in the
  task. **Size:** small fix.

### ADHD-8 minor: "Keep a plan" stands under the New line with a solid blue button on every visit

- **Area:** ui/src/coordinator/memory (`PlanOffer.svelte`), placement in `Page.svelte`
- **Screen / window:** Coordinator page, 1440x900 and 1280x800.
- **Steps:** Start "Write the notes" (one task is enough); leave and come back.
- **Expected:** after a break, the first solid button is the one that decides what waits.
- **Actual:** "This has several steps. Keep a plan so you can see where it is? Not now /
  Keep a plan" sits right under New, before the tray, with a primary button the same
  blue as "Show changes · 3" (runs 2, 8, 10, 11). With one task, "several steps" is not
  what she sees.
- **Why it matters for Marta:** two primary buttons compete for her first press; the
  one nearest her eye is a setting, not a decision.
- **Suggested fix:** make "Keep a plan" a quiet button, and offer it once after the
  second task in a row instead of on every visit. **Size:** small fix.

### ADHD-9 minor: Rows reorder while tasks start; parts that wait jump to the top of their branch

- **Area:** ui/src/list (`groups.ts` sort, `branch.ts` "those that wait come first")
- **Screen / window:** task list, 1440x900.
- **Steps:** With the pointer away from the list, start four tasks one after another;
  sample row positions every 250 ms.
- **Expected:** new rows join at the end; a row moves only when she acts.
- **Actual:** "Questions about TestFlight" moved from y=502 to y=252 (above "Write the
  notes") within 2 s, pushing three task rows and their branches down 34 px; 43 layout
  shifts, sum 0.196 over 10 s. With the pointer resting on the list the rows hold
  (only 2 changes under the pointer), which is good.
- **Why it matters for Marta:** she types in the box, glances back at the list and the
  task she just started is not where she saw it.
- **Suggested fix:** hold the order while the Coordinator box has focus too (the same
  hold as for the pointer), and inside a branch keep spawn order and let the glyph
  say who waits. **Size:** small fix.

### ADHD-10 polish: The guide says nothing about the agent tree, Skip or "While you were away"

- **Area:** docs/guide (`first-task.md`)
- **Steps:** Search `docs/guide/` for fold, Skip, away.
- **Expected:** one line each where the guide explains the list and questions.
- **Actual:** none of the three appears; the guide still describes the list without
  the branch.
- **Why it matters for Marta:** she skims the guide once; what is not there she never
  finds (the fold chevron is 14 px).
- **Suggested fix:** add one sentence each in "Your first task". **Size:** small fix.

### Still open from earlier rounds

- still open: ADHD-7 (2026-12-07) - the task header's corner side button still carries
  its own count ("3", "2") next to the rail's warm dot on Agents.
- still open: ADHD-8 (2026-12-04) - Keep still stands behind "Show changes · 3" in the
  tray; could not check the Look path because of ADHD-1.

## What worked well

- Nothing moves once tasks settle: 0 running animations in 9 samples after the first
  5 s with four tasks.
- With the pointer on the list, rows hold still while tasks start and change.
- A half-typed Coordinator message survived a 25-minute break and a reload, with a quiet
  "Draft kept" under the Coordinator row; a half-typed task reply survived a 40-minute
  break.
- A second break with nothing new shows no away line: quiet when there is nothing to say.
- The message capsule (React, Reply, Copy, Edit) and the time ("now") appear only on
  hover, take no room and do not flicker while she reads (4 changes in a 550 px sweep).
- Skip in the task sits on the question's title line, quiet, away from the answers, and
  the asker is told at once.
- The fold choice and the side rail's warm dot on Agents are quiet and do not animate.
