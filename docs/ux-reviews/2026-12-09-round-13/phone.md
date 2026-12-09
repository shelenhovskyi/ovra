# Phone-only person: round 13

Build: 919fa5d (dev, 2026-12-08 22:51), headless, shared daemon with the
scripted fake agent, Chromium (Playwright), phone 390x844 (`isMobile`,
`hasTouch`, DPR 2), computer 1280x800 for comparison only.
Scope: item 10 (phone: plan progress in the status ring, Edit on own
lines) and how items 1, 3, 4 and 5 reach the phone (a task's agents,
editing your line, Skip, what happened while away). Fixtures: `small`
(seeded). Pairing used the fake phone listener of
`tests/e2e/specs/phone-app.spec.ts`. Fake recipes: "Plan and add Sign in
with Apple", "Write the notes", "Split the docs into parts", "Todo check of
bug 63964", "Broken build fix". Seven script runs.

Persona: a person who leaves agents working on the computer and follows and
answers them only from the phone app, in short glances between meetings.
Built from `agents/personas/newcomer.md` (Nadia: mouse-first, reads every
message literally, error codes scare her, expects every state to say what
is going on) plus the relevant traits of `agents/personas/adhd-user.md`
(Marta: scans instead of reading, is away for minutes or hours, needs "what
needs me" first with one clear next action, needs her own words next to
each task, wants to act at once and undo).

## Summary

She can follow and answer from the phone. Needs you puts every request
and question first, with big buttons. Answering works in one tap, and a
long press does edit her own line (the edit reaches the agent and both
screens say "edited"). Where she gets stuck: a task she opens from Tasks
lands at the end of a long log, and its questions, plan and agents are
700 to 950 px above it. The question cards on the phone have no Skip and
do not say which agent asks. The phone's away line gives only counts, and
it says "ended" when a task failed. Item 10 is mostly invisible to her.
She found Edit only because the guide says "long press". The ring never
drew progress in any state she met: the computer's plan was at 3 of 4 the
whole time, but the phone ring showed none of it.

## Findings

### PHN-1 major: A waiting task opens at the end of its log; the questions it says wait are a screen and a half above

- **Area:** ui/src/mobile (`Task.svelte`, `<Screen ... stick>`; `Screen.svelte` follows the end)
- **Screen / size:** a task's page; 390x844.
- **Steps:** 1. Start "Plan and add Sign in with Apple" (from the phone's
  Coordinator or the computer). 2. On the phone, open Tasks and tap the
  row, which reads "3 questions". 3. Do not scroll.
- **Expected:** the header says "Asks you · 3 questions", so the first thing
  under the header is the first question and its buttons, the way Needs
  you shows it.
- **Actual:** the page opens at the newest log line: "Agent apple-server
  asked for review", "I test on the website first...". The body is scrolled
  to 946 of 1609 px (663 px visible). The plan card sits at y = -818, the
  three question cards at -750, -568 and -386, all above the screen, behind
  about 15 step and note lines. No question, button or plan step is in
  view, and nothing in the header can be tapped to reach them. The same
  holds for the Agents list. On "Split the docs into parts" it sits at
  y = -584 (scrolled to 952 of 1615). Screenshot:
  `phn1-task-opens-at-bottom-390.png`.
- **Why it matters for this persona:** a glance between meetings is "open
  it, answer, put the phone away". She reads "3 questions" and sees none.
  She has to know to swipe up past a log she does not understand. Nadia
  may decide the questions are gone.
- **Suggested fix:** while the task waits for the person (`task.asking` or
  `task.questions` not empty), open the page with its first card at the top
  and follow the end only when nothing waits.
- **Size:** flow change. Alternatives: (a) as above, open at the first card
  while something waits, at the end otherwise; (b) keep the end, but pin the
  waiting cards (or a "3 questions" bar that jumps to them) just above Reply
  in the sticky foot, so they are always in reach.

### PHN-2 major: No Skip on the phone: a question that no longer matters can only be answered or left

- **Area:** ui/src/mobile (`QuestionCard.svelte`; the computer's is `ui/src/task/AskCards.svelte:101-108` and `ui/src/needs/NeedsList.svelte:178`, `SKIPPED` in `ui/src/board/boards.svelte.ts`)
- **Screen / size:** Needs you and a task's page; 390x844.
- **Steps:** 1. Start "Plan and add Sign in with Apple", "Todo check of bug
  63964", "Write the notes" and "Broken build fix". 2. On the phone open
  Needs you. 3. Look for a way to drop "Which system should the next check
  run on?".
- **Expected:** the same quiet Skip that every question card has on the
  computer (in the task and in Needs you), so the asker hears it was
  skipped.
- **Actual:** 0 Skip buttons on the phone (counted on Needs you and on the
  task page). The computer's Needs you shows Skip on all 3 of the same
  questions (`d31` in the run). On the phone the only way is "Other" →
  type "Skipped" → Answer, which takes 3 steps and the keyboard. Needs you
  had 8 cards, 1920 px of content in a 708 px view (2.7 screens), with 15
  buttons and 177 words.
- **Why it matters for this persona:** Marta's whole phone use is clearing
  that list between meetings. A question she does not care about stays on
  top of the list, keeps the badge lit, and every glance shows it again.
- **Suggested fix:** add the computer's quiet Skip to `QuestionCard.svelte`.
  It calls `phone.answer(task, entry.id, SKIPPED)`, which the phone may
  already do (`board.answer`), and arms like the other options.
- **Size:** small fix.

### PHN-3 major: Question cards do not say which agent asks; the phone shows two identical cards where the computer shows one, and counts differ

- **Area:** ui/src/mobile (`QuestionCard.svelte`, `CardHead.svelte`, `tasks.ts:212-236`)
- **Screen / size:** Needs you, Tasks, a task's page; 390x844; computer 1280x800 for comparison.
- **Steps:** 1. Start "Plan and add Sign in with Apple". 2. On the phone,
  open Needs you. 3. Compare with the task on the computer.
- **Expected:** a card from a part says which part asks (the computer
  prints "apple-button" on the card, `AskCards.svelte:50`, from
  `entry.author`). The phone and the computer count and show the same
  questions.
- **Actual:** the phone shows two cards with exactly the same words:
  "Question / Plan and add Sign in with Apple / The sign-in check calls
  Apple's server. / Network: allow appleid.apple.com in this task's
  browser / Not now · Apply". Nothing tells them apart. The Tasks row and
  the task's header say "3 questions". The computer's task page shows 2
  cards: one settings card labelled "apple-button", and the gathered
  question. Its Needs you counted "1 question" for the same task at
  another moment. Screenshot: `phn2-needs-you-no-asker-no-skip-390.png`
  (the computer: `d50-desktop-apple.png` in the run).
- **Why it matters for this persona:** Nadia reads literally. Two identical
  cards look like a bug or a double tap, and she does not know whether to
  press Apply twice. Seeing "3" on the phone and "2" on the computer makes
  her distrust both.
- **Suggested fix:** pass the asker into the card. `CardHead` gets
  `entry.author.kind === "worker" ? name : null` and shows it beside the
  task title, as `ApprovalCard` already does with `who`. Use the same
  selection of open questions as the computer (`AskCards` entries) for
  `tasks.ts` `questions`, so both screens count the same.
- **Size:** small fix (the name); the duplicate needs the cause found in
  `phoneTasks`' question source.

### PHN-4 minor: "Since you left" gives counts only, says "ended" for a failure, and the phone's Coordinator has no "While you were away"

- **Area:** ui/src/mobile (`away.ts`, `Home.svelte:46`, `Coordinator.svelte`); the computer's block is `ui/src/coordinator/Page.svelte:450-490, 1156-1170` and `waits.ts` `awayWords`
- **Screen / size:** Needs you and Coordinator; 390x844.
- **Steps:** 1. Pair, open Needs you, put the phone away (visibility
  hidden). 2. On the computer start "Write the notes" (turns ready) and
  "Broken build fix" (fails), plus two that ask. 3. Come back to the phone.
- **Expected:** the same answer the computer gives on its Coordinator page
  after a break: "While you were away · 40 min", then each task that
  finished or failed with its one line of outcome. A tap opens that task.
- **Actual:** one dashed line: "Since you left (1 min): 1 ready, 1 ended".
  It names no task, and "ended" hides that one *failed*. Tapping it opens
  the whole Tasks list, unfiltered. The phone's Coordinator tab shows only
  the conversation, with no away block. The line's duration is reckoned
  when the last change arrives, not when she looks: the phone clock was
  moved 40 min forward and it still said "1 min". Hours round to whole
  hours ("1 h" for 89 min), where the computer says "1 h 29 min".
  Screenshot: `phn2-needs-you-no-asker-no-skip-390.png` (top).
- **Why it matters for this persona:** Marta "forgets what she asked for and
  needs her own words next to each task". A count makes her open Tasks and
  read everything again. The failed task is the one she must act on, and
  the word "ended" makes it sound finished.
- **Suggested fix:** under the line, list the changed tasks as rows (title,
  glyph, and the outcome line the computer uses, `sinceItems`). Say
  "1 failed" rather than "ended" for failed, check-failed and setup-failed.
  Use `awayWords`, and work out the duration when the screen shows.
- **Size:** flow change. Alternatives: (a) the rows under Needs you's line,
  as above; (b) keep one line, but make it open Tasks filtered to the
  changed tasks, with "failed" spelled out.

### PHN-5 minor: A task's agents on the phone never step back: every finished part is a full row saying "Done", while the computer says "Ready for review"

- **Area:** ui/src/mobile (`Task.svelte:217-250`, `tasks.ts` `phrase`); the computer's fold is `ui/src/list/AgentRows.svelte`, `branch.ts`, `agent-fold.svelte.ts`
- **Screen / size:** a task's page, Agents; 390x844.
- **Steps:** 1. Start "Split the docs into parts" (8 parts) and "Write the
  notes" (3 parts). 2. Open each task on the phone and swipe up to Agents.
- **Expected:** as on the computer: finished agents step back to small
  names, showing the latest 3 plus "+N more". Their word matches the
  computer's ("Ready for review" while their work waits for the person).
- **Actual:** 8 full rows of 56 px each (the list is 487 px tall), all with
  the same word "Done" under a cut slug ("customer-portal-notification-
  settings-mv"). For "Write the notes" the three rows say "Done" while the
  computer's task list and part picker say "Ready for review" for each.
  There is no fold. Screenshot: `phn4-agents-done-not-ready-390.png`.
- **Why it matters for this persona:** she scans for the one row that is
  different. Eight identical rows hide it, and "Done" next to "Ready for
  review" in the header tells two stories.
- **Suggested fix:** reuse the computer's rule (`branch.ts`). Working and
  waiting agents stay full rows; finished ones collapse to the latest 3
  plus a "+5 more" row. Give a part with a review waiting the word
  "Ready for review" (the row already computes `waits`).
- **Size:** small fix.

### PHN-6 minor: Edit on the phone is an invisible long press; the same gesture means React on the other side; a lead's brief looks like your own line

- **Area:** ui/src/mobile (`Task.svelte:270-282`, `Coordinator.svelte:131-140`, `press.ts`, `lines.ts:50-64`)
- **Screen / size:** a task's page and Coordinator; 390x844.
- **Steps:** 1. Reply "Use the black button" to the Apple task. 2. Tap the
  bubble. 3. Long-press it (450 ms). 4. Open the part "apple-button" from
  Agents.
- **Expected:** a way to edit that she can see (the computer has a capsule
  with Edit over her message). Only her own words look like her own.
- **Actual:** a tap does nothing (0 edit fields). A long press opens the
  field, with Cancel and Save at 44 px each, and works: "edited" shows on
  the phone and on the computer, and the core logs "the person edited a
  message". Nothing on screen hints at it. The same long press on an agent's
  line opens six emoji, and on a line with attachments (Coordinator) it does
  nothing. The bubbles carry no `user-select: none` or
  `-webkit-touch-callout: none` (grep in `ui/src/mobile`), so on an iPhone
  the system's text selection is likely to fight the press (not checked on
  a device). On a part's page the lead's brief "Plan part: add the Apple
  button to the sign-in page." is drawn as her own right-hand bubble
  (`lines.ts` treats every `user_text` not from Ovra as "you"). It cannot be
  edited, and she never wrote it.
- **Why it matters for this persona:** Nadia does not guess gestures. She
  found Edit only because the guide mentions "a long press on the phone".
  A bubble that looks like hers but will not edit reads as broken.
- **Suggested fix:** a tap on her own bubble shows a small Edit chip
  under it (one more tap). Draw briefs from the lead or the Coordinator as a
  note ("Brief from the task") rather than as her bubble. Add
  `-webkit-touch-callout: none; user-select: none` while a press is held.
- **Size:** flow change. Alternatives: (a) tap shows an Edit chip under her
  newest line only; (b) keep the long press, but show a one-time hint
  "Hold your message to edit it" under her first sent line, then never
  again.

### PHN-7 minor: A failure reaches the phone as "Failed · Failed: API Error: 529 Overloaded", with nothing to do

- **Area:** ui/src/mobile (`tasks.ts` note, `TaskNote.svelte`, `Home.svelte:80`); the computer's wording is `ui/src/kit/plain-error.ts`
- **Screen / size:** Needs you's Failed card and the task's page; 390x844.
- **Steps:** 1. Start "Broken build fix". 2. On the phone open Needs you,
  then tap the card.
- **Expected:** the computer's words: "Failed. Claude's servers are busy
  right now.", and a way to try again (or at least to say what happens
  next).
- **Actual:** the card says "Failed / Broken build fix / Failed: API Error:
  529 Overloaded". The task's state line says "Failed · Failed: API Error:
  529 Overloaded" ("Failed" twice). The log line says "Brief sent · The last
  turn failed (API Error: 529 Over…" (cut). The page has no reply box and no
  button. Screenshot: `phn5-failed-raw-error-390.png`.
- **Why it matters for this persona:** Nadia: "error text with codes scares
  her". This is the one item from her break that needs her, and the phone
  offers no step.
- **Suggested fix:** run the note through `plainError` as the computer does.
  Drop the repeated "Failed:" when the state word says it. If the computer
  can resume a failed task, offer that as one button; if not, say "Open it
  on your computer to try again."
- **Size:** small fix (words); the resume button is a flow change.
- Still open: DYS-2 (on the phone; the computer now says it plainly).

### PHN-8 minor: Editing a Coordinator line that already started a task says only "edited"; with the fake it started a second task named "<ovra-note>"

- **Area:** ui/src/mobile (`Coordinator.svelte`); naming of a started task in `crates/core` (`agents::naming` logged "could not name the task: no answer"), lines from `ui/src/coordinator/export.ts`
- **Screen / size:** Coordinator; 390x844.
- **Steps:** 1. On the phone's Coordinator send "Plan and add Sign in with
  Apple". 2. Long-press the line, change it to "Plan and add Sign in with
  Apple, website only", Save.
- **Expected:** she learns what the edit reaches. The task started from the
  old words is running; does it now do "website only"?
- **Actual:** the line shows the new words and "edited". The started task
  keeps its old title and brief. The fake Coordinator answered the edit
  note by starting another task, listed as `Started "<ovra-note>".` (raw
  tag, with "2 waiting" on Needs you). The fake's choice to start a task is
  scripted, but the raw internal tag as a task title is Ovra's fallback
  when naming fails. Screenshot: `phn6-coordinator-edit-ovra-note-390.png`.
- **Why it matters for this persona:** she edits to correct a running task.
  She cannot tell whether it heard her, and a second task with a code-like
  name appears that she did not ask for.
- **Suggested fix:** never use text inside `<ovra-note>` (or any tag) as a
  task title. Strip it and fall back to the person's edited words. After
  saving an edit of a line that started a task, show one line under it:
  "‘Plan and add Sign in with Apple’ started from the old words".
- **Size:** flow change. Alternatives: (a) send the edit on to the started
  task as a reply, and show "Sent to the task" under the line; (b) the line
  above, with a "Tell the task" button.

### PHN-9 minor: The plan's progress never shows on the phone row while the task waits for her, the state she sees most

- **Area:** ui/src/kit (`StatusGlyph.svelte:28`, progress drawn only for `kind === "working"`); ui/src/mobile (`Tasks.svelte:56-66`)
- **Screen / size:** Tasks; 390x844.
- **Steps:** 1. Start "Plan and add Sign in with Apple" (the lead sets 4
  steps). 2. Watch the phone's Tasks row from start to finish, polling
  every 50 to 80 ms (two runs), and once more after answering the gathered
  question.
- **Expected:** item 10: "plan progress drawn in the task's status ring", so
  a glance at Tasks says how far the plan is.
- **Actual:** no `[data-progress]` element appeared in any run. The row went
  straight from nothing to "Asks you" with a plain "?" glyph and
  "3 questions", later "2 questions". The computer meanwhile showed
  "Test the whole sign-in · 3 of 4". "3 of 4 steps done" is only in the
  row's `aria-label`. With the fake agent the lead is never "working" long
  enough to be seen, so I could not judge the drawn ring itself. Crop:
  `p70-row-2.png` in the run.
- **Why it matters for this persona:** she looks at the phone when it
  buzzes, that is, when a task asks. That is exactly when the progress is
  not drawn.
- **Suggested fix:** draw the plan arc for the needs-you glyph as well (the
  ring is there; only the "?" is inside), or add "· step 3 of 4" to the
  row's note line when a plan exists and the task waits.
- **Size:** flow change (the computer shares the glyph). Alternatives:
  (a) arc on every glyph that has a plan; (b) the words in the note line on
  the phone only.

### PHN-10 polish: Times are missing on the phone, and an edit is announced twice

- **Area:** ui/src/mobile (`Task.svelte`, `Coordinator.svelte`); the computer uses `ui/src/agents/SentAt.svelte`
- **Screen / size:** a task's page and Coordinator; 390x844.
- **Steps:** 1. Reply to a task from the phone, then edit the reply.
- **Expected:** as on the computer: a time under messages ("17m ago · edited"),
  said once.
- **Actual:** no message on the phone has a time (0 matches for "ago" or
  "just now" on the page). After the edit the bubble ends in "edited", and
  a separate note line under it says "Your edit sent" (the same on the
  computer). Screenshot: `p52-edited.png` in the run.
- **Why it matters for this persona:** after a break the times are how
  she tells new from old. "edited" plus "Your edit sent" says one thing
  twice.
- **Suggested fix:** show `SentAt` under the last message of each run of
  messages on the phone ("17m ago · edited"), and drop the "Your edit sent"
  note when the bubble already says "edited".
- **Size:** small fix.

## What worked well

- Pairing and the four tabs (Needs you, Tasks, Coordinator, Computer) at
  the bottom are clear. Needs you puts each request and question first,
  with options at 44 px and their consequences under them. One tap
  answered "Website only", and the card left the list.
- Editing works end to end once found. Cancel and Save are 44 px, the
  edit reaches the agent (`agents.edit_sent`, and
  `coordinator.edit` for the Coordinator), and "edited" shows on both the
  phone and the computer.
- Tasks groups by project, the filter chips count what is there, and "N
  questions" / "+3 −0 · 3 files" under each title is short enough to scan.
- A task started from the phone's Coordinator never runs at Bypass, and
  "Ask first" sits next to the box where she types.
