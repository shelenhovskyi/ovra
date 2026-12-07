# Marta, the developer with ADHD: round 12 (2026-12-07)

Build: 27e13895, headless, Chromium 153.0.8010.12 (Playwright), 1440x900 and 1280x800.
Scope: side icon rail, layout switcher and full side, unread dots and the New line,
done tasks folding, the plan metro line and ring, "!" commands, with a "Plan and ..."
task and a "Split ..." task running at once (plus one or two plain "Fix ..." tasks).
Fixtures: `small`. Nine scripted runs; screenshots in
`/mnt/project-files/ovra/ux-round-12/adhd/`.

## Summary

Marta could hand off three tasks, step away, come back and decide them, but hiding
the task list to focus on one conversation blanks the whole window, which costs her
the most of anything in this round. The other costs are about trust in the signals: the
plan page says "13 things wait for you" while Needs you says 3, every new task row
gets an unread dot within two seconds (so the dot means nothing), her own answer
comes back as "1 new reply" with the New line above her own words, and raw
`<untrusted origin="plan">` markup is the first line after New in every task. The
calm parts work well: nothing animates while tasks run (0 running animations
sampled every 1.5 s for 18 s), rows hold still, drafts survive the full side, Esc
and a task switch, and the metro line is the clearest "where are we" view in the app.

## Findings

### ADHD-1 blocker: Hiding the task list blanks the conversation; the window goes empty

- **Area:** ui/src/shell (`ListShell.svelte`, `.places.no-list`, line ~745)
- **Window:** 1440x900 and 1280x800, Coordinator page and task page.
- **Steps:** 1. Open any task (or stay on the Coordinator). 2. Press the first layout
  button in the top bar ("Show the task list", pressed) or Mod+B to hide the list.
  3. Optional: with the side open on Files, do the same.
- **Expected:** the list goes away and the conversation takes its room: one
  conversation, nothing else.
- **Actual:** the conversation is gone too. Measured `centre-place` box:
  `8,48,0x844` (0 px wide) with the side closed; with the side open the centre is
  `display: none` and the side sits on the left with grey space to its right, while
  the "conversation" button still reads pressed. The rail jumps from the right edge to
  the left edge (`adhd-1-list-hidden-blank-1280.png`). The half-typed draft survives,
  but she sees nothing to type it in. Likely cause: `grid-template-columns: 0 0
  minmax(0, 1fr)` while `.list` and `.handle` are `display: none`, so the centre is
  auto-placed into the first, 0 px column.
- **Why it matters for Marta:** hiding the list is exactly what she does to stop
  being pulled by other rows. Instead the screen changes under her into an empty
  window and she has to work out which of three look-alike buttons brings it back.
- **Suggested fix:** give `.centre` and the side explicit `grid-column`s, or make
  `no-list` use `grid-template-columns: minmax(0, 1fr)` with the hidden items out of
  the grid; add a layout e2e step that hides the list and checks the centre's width
  is more than 0. **Size:** small fix.

### ADHD-2 major: The plan page says "13 things wait for you" while Needs you says 3, in a solid orange bar

- **Area:** ui/src/coordinator/memory (`PlanLine.svelte`, `hands`)
- **Window:** 1440x900.
- **Steps:** 1. Give the Coordinator a plan (`[PLAN goal: ...]`, three stops).
  2. Start "Plan and add Sign in with Apple", "Split the settings pages work" and
  "Fix the typo in the README". 3. Press the ring on the Coordinator row.
- **Expected:** the plan page counts the same things as the top bar's Needs you, or
  does not count at all, since Needs you is always on screen.
- **Actual:** "13 things wait for you." (10 in a run without the README task). Same
  moment: top bar "Needs you · 3", the Coordinator page shows 2 "Ready for review" plus
  2 questions (`adhd-2-plan-13-things-vs-needs-3.png`). `hands` counts every entry in
  `liveNeeds` whose lead is in the project, so each part's request and review is one
  more "thing". The bar is the loudest element in the app: dark text
  `rgb(28,27,25)` on solid `rgb(184,98,0)`, 3.9:1 at 15 px (under 4.5:1). "Show"
  leaves the plan for the Coordinator conversation, not for any of the 13.
- **Why it matters for Marta:** three different numbers for "what needs me" on one
  screen; she trusts none and checks each task by hand, which is the work Ovra should
  take off her.
- **Suggested fix:** count with the same rule as Needs you (one per task, from
  `needs/live.svelte.ts`' grouping) or drop the count and keep one quiet line,
  "Waits for you: 3. Show" in the normal surface with a warm dot. **Size:** small fix.

### ADHD-3 major: Raw `<untrusted origin="plan">` markup is the first thing after the New line in every task

- **Area:** ui/src/agents (`steps.ts`, the notes the UI recognises); text from
  `crates/core/src/orchestration/plan.rs` `for_lead`
- **Window:** 1440x900 and 1280x800.
- **Steps:** 1. With a plan on, start any task from the Coordinator. 2. Open the task.
- **Expected:** a quiet one-liner such as "Part of the plan: Server check", or
  nothing (the plan page already shows which stop a task belongs to).
- **Actual:** right under the New line, in grey text: `From the project's plan, as
  data: the goal <untrusted origin="plan">Ship sign-in</untrusted>; this task is part
  of the stop <untrusted origin="plan">Server check</untrusted>`
  (`adhd-3-untrusted-tags-after-new.png`). The same in the Split task. `steps.ts`
  strips these tags only for the context, failure and command notes.
- **Why it matters for Marta:** the New line is where she starts reading after a
  break; the first thing there is machine text she has to decode and skip.
- **Suggested fix:** recognise the `From the project's plan, as data:` note in
  `steps.ts` like `FAILED_NOTE` and render it as a quiet line with the stop name, or
  fold it into the step header. **Size:** small fix.

### ADHD-4 major: Her own answer from the Coordinator page marks the task "1 new reply"; the New line sits above her own words

- **Area:** ui/src/agents (`unread.svelte.ts`, `apply`)
- **Window:** 1280x800.
- **Steps:** 1. Start "Plan and add Sign in with Apple"; open it once (dot clears).
  2. Go to the Coordinator, press "Send 1 answer" for the gathered question.
  3. Look at the list; reload (a break); open the task.
- **Expected:** no dot; she answered, nothing new was said to her.
- **Actual:** the row reads "Plan and add Sign in with Apple, 1 new reply" before and
  after the reload, and inside the task the New line is drawn right above her own
  bubble "Website and phone app", with nothing new from the agent under it
  (`adhd-4-new-line-above-own-answer.png`). Log: the answer reaches the lead as
  `user_text` with `"from":"ovra"` (a board delivery whose entry has
  `author="person"`), followed by an empty `turn_end`, which `apply` counts as a
  reply. Same pattern as ADHD-3 of 2026-12-05 on the Coordinator row, now on task rows.
- **Why it matters for Marta:** a dot that lights up for her own decisions teaches
  her to ignore dots, and the New line sends her to re-read what she just did.
- **Suggested fix:** in `apply`, treat a board delivery whose entries are all
  `author="person"` like a person's message, and count a `turn_end` as a reply only
  when an agent `text` came since the last mark. Unit test in `unread.test.ts`.
  **Size:** small fix.

### ADHD-5 minor: Every new task gets an unread dot at once; on blue "Ready" rows the blue dot is almost invisible

- **Area:** ui/src/agents (`unread.svelte.ts`), ui/src/list (`KindIcon.svelte` /
  `Row.svelte` dot style)
- **Window:** 1440x900.
- **Steps:** 1. Start three tasks from the Coordinator. 2. Watch the list for 2 s.
- **Expected:** a dot only for news in a conversation she has already looked at; a
  task she never opened is all new by definition and its state word already says
  what it needs.
- **Actual:** after 1.5 s: "Plan ..., 6 new replies", "Split ..., 9 new replies",
  "Fix ..., 4 new replies": every row carries the dot (`list-crop` in run 5). Each
  row already sits under "Needs you" with its own glyph. On "Ready for review" rows
  the accent dot sits on a blue check glyph of nearly the same blue, so she cannot
  tell read from unread there; on the orange "?" glyph it is visible.
- **Why it matters for Marta:** one more marker on every row, which tells her
  nothing new and dulls the one case that matters (a reply after she read the task).
- **Suggested fix:** start counting only after the first open (`#from` set on first
  `read`), and draw the dot with a 1.5 px ring in the list surface colour, or as a
  dot after the name instead of on the glyph. **Size:** small fix.

### ADHD-6 minor: Leaving a task with the side open switches the side to Git with "Commit 3 files"

- **Area:** ui/src/side (`Side.svelte`, tab choice when the task tabs go away)
- **Window:** 1440x900 and 1280x800.
- **Steps:** 1. In a task, open Changes in the side (Show changes). 2. Keep, then
  click the Coordinator row. 3. Reload.
- **Expected:** the side closes with the task it belonged to, or keeps a neutral tab
  (Files).
- **Actual:** the Coordinator page opens beside a Git panel: "3 changed files",
  "Describe your change", "Commit 3 files", and it is still there after the reload
  (`03-coord-after-keep`, `05-reload` in run 5). She never asked for Git.
- **Why it matters for Marta:** a panel that changes on its own to a new call to
  action ("Commit") is exactly the pull she wants to avoid after deciding.
- **Suggested fix (flow change):** A) when the open tab is a Task tab and no task
  is open, close the side and reopen it on that tab with the next task; B) fall back
  to Files, never to a tab with an action. **Size:** flow change.

### ADHD-7 minor: Four ways to open the side on one task screen, two of them with their own counts

- **Area:** ui/src/centre (`TaskCentre.svelte`, the `corner` button), ui/src/side
  (rail `warm-dot`)
- **Window:** 1440x900.
- **Steps:** Open the Split task with the side closed and count signals.
- **Expected:** one place to open the side, one count of what waits.
- **Actual:** top bar side button; header corner button with a superscript "8"; the
  rail (Parts with a warm dot, Changes, Terminal, Preview, Activity, then Project
  Files, Git, Terminal); and "Show changes · 8" in the dock. Plus "Needs you · 2" with
  two glyphs in the top bar and the row glyph. That is three counts (2, 8, 8) and two
  dots on one screen for one decision.
- **Why it matters for Marta:** she scans for one bold thing; here five things ask
  for her eyes and two numbers repeat each other.
- **Suggested fix:** drop the header corner button (or its count) now that the rail
  is always on screen; keep the count only on "Show changes". **Size:** small fix.

### ADHD-8 minor: After Keep, the kept task stays under "Needs you"; unfolding "2 done" lists the tasks in a different order

- **Area:** ui/src/list (`ProjectBlock.svelte`, `groups.ts` `foldDone`)
- **Window:** 1280x800 and 1440x900.
- **Steps:** 1. Keep two Fix tasks, one after the other. 2. Click the Coordinator row,
  move the pointer out of the list. 3. Open "2 done".
- **Expected:** a decided row stays put (good) but not under the "Needs you"
  heading; the fold keeps the order she saw.
- **Actual:** while held, "Fix the typo in the README · Kept" sits under the "Needs
  you" heading (run 4, 5). After the pointer leaves they fold into "2 done" (good,
  calm). Before folding the second kept task was above the first (190 px vs 238 px);
  unfolded, the first is above the second (224 px vs 258 px). One kept task alone
  never folds (fold needs two), which is fine.
- **Why it matters for Marta:** "Needs you" must mean needs her; and a list that
  reorders on open makes her re-scan.
- **Suggested fix:** while held, draw kept rows below the Needs you block without
  moving the others (dim them in place is enough); keep the same sort inside the
  fold as outside it. **Size:** small fix.

### ADHD-9 polish: The plan ring and the step icon look like loading spinners

- **Area:** ui/src/list (plan ring on the Coordinator row), ui/src/task (`Steps.svelte`)
- **Window:** 1440x900.
- **Steps:** Look at the Coordinator row with a plan, and at the step line of a
  task that waits for her answer.
- **Expected:** a still, finished-looking progress mark.
- **Actual:** "0/3" and "1/4" use a thin, partly drawn grey circle, and the current
  step ("Test the whole sign-in, 3 of 4") uses a dashed circle, while the row says
  "Asks you". Neither animates (0 running animations measured), but both read as
  "busy", which contradicts "waits for you".
- **Why it matters for Marta:** a spinner shape tells her "not yet, come back later"
  on a task that is waiting for her.
- **Suggested fix:** a filled pie or a "1/4" text alone for the ring; for a step
  whose task waits for the person, the waiting glyph instead of the dashed circle.
  **Size:** small fix.

### Still open from earlier rounds

- still open: ADHD-8 (2026-12-04) - Keep appears only after "Show changes" was
  pressed once per part: 3 presses for a README typo task, 8 for the Split task,
  before "Keep all" shows.
- still open: ADHD-3 (2026-12-05) - same mechanism now also on task rows (ADHD-4 here).

## What worked well

- Calm while two big tasks run: 0 running animations in 12 samples over 18 s, no
  rows jumped, no panel opened by itself, focus stayed where she left it.
- Drafts survive: a half-typed task reply was still there after hiding the list,
  opening the full side, Esc twice and switching to the Coordinator and back.
- The full side keeps the top bar: "Needs you · 3" stays visible and opens the task
  list over the full side; Esc steps back one level.
- "!ls" runs in place as a card with "Goes to Claude with your next message / Leave
  it out"; nothing else on screen moves.
- The metro line: four stops, done part solid, now ringed, each stop listing its
  tasks as links. The fastest "where are we" answer in the app.
- The Coordinator's New line after she was away sits right above "Started a task"
  and the waiting list, and is in view on arrival.
- "2 done" folds two kept tasks into one quiet line once the pointer leaves the list.
