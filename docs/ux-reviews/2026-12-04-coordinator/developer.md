# Andrii, the senior backend developer: new Coordinator (2026-12-04)

Build: f0296d7, headless, Chromium 153.0.8010.12, 1440x900.
Scope: the Coordinator as a partner (answers, starts tasks, reports), Decides
(Asks you / Balanced / On its own) and Decided lines, the steps checklist and
"n/4" on the row, the "Coordinator ›" breadcrumb, parts asking their lead
(ADR 0027) and the gathered question, settings request cards (Apply / Not
now), Needs you, coming back after a break, the side (Parts, Changes,
Terminal). Fixtures: `small`, `monorepo`. Scripted fake agent. Seven walks;
screenshots in `/mnt/project-files/ovra/ux-coordinator-2026-12-04/developer/`.

## Summary

Andrii can hand three to five tasks to the Coordinator from the keyboard
(Ctrl+Enter keeps focus in the box, about 0.4 s per task) and can keep a
three-part task with four keys (Mod+Shift+D three times, then Mod+Shift+K).
The worst problems are on the way from "ready" to "kept / sent back": a line
comment he wrote is dropped without a word when he keeps, Mod+J walks the
items inside one task without showing that anything changed, and "Ask for
changes" then goes to one part that the form does not name; settings cards
come once per part, so one decision about one site costs two Applies. The
Coordinator itself reads well and the parts really do stop talking to him,
but the review path still makes him re-check where each key press landed.

## Findings

### DEV-1 major: Keep drops an unsent line comment without a word

- **Area:** ui/src/review (DecisionBar, `review.keep`)
- **Steps:** 1. Send "Fix the flaky login test" (fake: three parts, each
  writes NOTES.md). 2. Open the task, press Mod+Shift+D three times until the
  bar shows "Keep all 3". 3. In the side's diff, focus the line number of
  line 1, Enter, type "Say which test was flaky.", Ctrl+Enter: the comment
  shows under the line with Edit / Remove. 4. Press Mod+Shift+K.
- **Expected:** a comment that has not been sent stops Keep: the bar says
  "Ask for changes · 1" and Keep asks "Keep and drop 1 comment?" (or Keep is
  not the default action while a comment waits).
- **Actual:** the centre bar still reads "Ask for changes | Keep all 3" with
  no count (the count only shows in the bar of the part the comment is on).
  Mod+Shift+K keeps all three parts; the comment is gone, the side says "No
  changes to review." (`dev1-comment-before-keep.png`,
  `dev1-comment-gone-after-keep.png`; log: `You kept docs, tests and lint`,
  no `review.comment` frame).
- **Why it matters for Andrii:** he comments on a line exactly because he
  wants that part back; a muscle-memory Keep merges work he meant to reject
  and throws away his words. He finds out only when he looks at the code
  again.
- **Suggested fix:** the task bar counts the comments of all its parts
  ("Ask for changes · 1"); Keep with pending comments asks once ("Keep and
  drop 1 comment" / "Send it instead"), on key and click alike.
- **Size:** small fix

### DEV-2 major: Mod+J stays inside one task, and "Ask for changes" then goes to a part the form does not name

- **Area:** ui/src/needs (`needs.next`), ui/src/review (ask form in the side)
- **Steps:** 1. Send "Fix the flaky login test" and "Add a rate limit to the
  API"; both turn "Ready for review". 2. Press Alt+J (Mod+J here): the Fix
  task opens. 3. Press Alt+J again, expecting the rate-limit task. 4. Ctrl+K,
  "Ask for", Enter; type "In README.md line 3, say the limit is 100 requests
  per minute."; Ctrl+Enter.
- **Expected:** the second Mod+J moves to the next task (or shows plainly
  which part of this task it moved to), and the ask form says who gets the
  message ("To tests" / "To the whole task").
- **Actual:** the header still says "Fix the flaky login test"; the side
  quietly switched to the part "tests". The form's only label is "What should
  the agent change?". The text went to part `tests` alone
  (`review.comment {"id":"r2"}`, `agents.message` on `s3`), not to the task
  he thought he was on (`dev2-ask-goes-to-one-part.png`). On the monorepo with
  five tasks, Alt+J three times showed the same task title three times
  (walk 7) before moving on.
- **Why it matters for Andrii:** he reads the title, not the chips. A
  precise comment sent to the wrong agent is worse than none: that part
  reworks for nothing and the real task stays as it was.
- **Suggested fix:** flow change. Option A: Mod+J moves task by task; a
  second key (or Mod+J inside a task's side) walks its parts. Option B: keep
  the order, but each press announces where it landed in the header ("Fix
  the flaky login test › tests") and the ask form names its recipient.
- **Size:** flow change

### DEV-3 major: one site, two settings cards, two Applies, and "Reply" on the Coordinator page

- **Area:** crates/core (orchestration, settings requests), ui/src/coordinator
- **Steps:** 1. Send "Plan and add Sign in with Apple". 2. Look at the
  Coordinator page and then the task page.
- **Expected:** the lead gathers its parts' requests (ADR 0027 for
  questions; the same spirit for settings): one card "Network: allow
  appleid.apple.com", asked by apple-button and apple-server, one Apply. On
  the Coordinator page the row's action says Apply / Not now, as the card
  does.
- **Actual:** two identical cards, each with Apply / Not now / Answer, one
  per part (`dev3-duplicate-settings-cards.png`). After one Apply the other
  stays (Apply buttons 2 -> 1). Both count in "Needs you" (4 for one task
  plus two ready tasks). On the Coordinator page both show as "The sign-in
  check calls Apple's server. Reply", which reads like a question.
- **Why it matters for Andrii:** each identical card is a re-read and a
  second press for a decision already made; "Reply" hides that it is an
  allowlist change he should look at.
- **Suggested fix:** dedupe requests by (task, setting, value) and list the
  parts on the one card; Apply answers all of them. On the Coordinator row,
  show "Apply" instead of "Reply" for a settings request.
- **Size:** small fix (UI dedupe) / flow change if the lead must gather them
  in core

### DEV-4 major: in "Asks you", the start proposal does not count as waiting, and "Nothing waits for you now" sits above it

- **Area:** ui/src/coordinator (`waitsNow`, proposal line), ui/src/needs
- **Steps:** 1. On the Coordinator page pick Decides: Asks you. 2. Send "Fix
  the flaky login test". 3. Leave the tab for 50 minutes and come back
  (visibility change with a fake clock).
- **Expected:** "This needs a task. Shall I start it?" is in Needs you and in
  the title bar count, with Start and Not now (spec section 3), and a key
  (Ctrl+Enter in the empty box, or a focused Start). The "back" line names it.
- **Actual:** the proposal has Start only, no Not now, no key (focus stays in
  the box). There is no Needs you count. After the break the page says
  "While you were away (50 minutes). Nothing waits for you now." and puts that
  line above the person's message, while the proposal waits just below it
  (`dev4-nothing-waits-but-start-waits.png`). Two buttons named "Start" are on
  the screen (the proposal's and the box's).
- **Why it matters for Andrii:** he comes back, reads "Nothing waits", leaves
  again; the task he asked for never starts.
- **Suggested fix:** count a pending start in the waiting list and Needs
  you; add Not now; name the proposal's button "Start the task"; put the
  away line last.
- **Size:** small fix

### DEV-5 minor: Mod+Shift+K does nothing, silently, until every part's changes were shown

- **Area:** ui/src/review (`review.keep`)
- **Steps:** 1. Open a three-part task that is ready for review (bar: "Ask
  for changes | Show changes · 3"). 2. Press Mod+Shift+K.
- **Expected:** Keep, or one line saying why not ("Show 2 more changes
  first", Mod+Shift+D).
- **Actual:** nothing happens and nothing is said (walk 3, screenshots 21 and
  23 identical apart from focus).
- **Why it matters for Andrii:** a key that does nothing looks broken; he
  presses again, then reaches for the mouse.
- **Suggested fix:** when Keep is gated, the key shows the gate as a short
  status and moves to the next unread change.
- **Size:** small fix

### DEV-6 minor: the palette does not find the Coordinator's own actions, and Decides is not a keyboard radio group

- **Area:** ui/src/palette, ui/src/coordinator, ui/src/keys
- **Steps:** 1. Ctrl+K and type "Decides", "On its own", "Start over", "New
  conversation". 2. Focus "Balanced" and press ArrowLeft, then Space.
- **Expected:** each is a palette command; the radio group moves and checks
  with the arrow keys and is one Tab stop.
- **Actual:** the palette only offers "New task <text>" for all four (and a
  file match for "Decides"). ArrowLeft leaves focus on Balanced and nothing
  changes. Reaching Decides from the box takes 13 Shift+Tab presses. The
  tooltips do not say that Decides does not change access (spec section 3).
- **Why it matters for Andrii:** "every action has a key and the palette
  finds everything" is his rule; Decides is the setting he will flip most.
- **Suggested fix:** register "Coordinator decides: Asks you / Balanced / On
  its own" and "New conversation" as commands; roving tabindex with arrows;
  add "Does not change what agents may access." to the group's tooltip.
- **Size:** small fix

### DEV-7 minor: the same task has two states at once, and "4/4" reads as done

- **Area:** ui/src/coordinator, ui/src/list (Row)
- **Steps:** 1. Send "Plan and add Sign in with Apple". 2. Compare the row
  and the Coordinator's "These wait for you".
- **Expected:** one state per task on one screen; the row's step count says
  what is done.
- **Actual:** the row says "Asks you 4/4" with a question glyph, the
  Coordinator line says "Ready for review" for the same task at the same
  time (`10-three-tasks.png`, walk 2). "4/4" appears while step 4 is "now"
  (title "Step 4 of 4"); next to finished rows it reads as complete.
- **Why it matters for Andrii:** he triages by scanning; two states and a
  full fraction send him into the task to find out which is true.
- **Suggested fix:** the waiting line takes the row's state (the most urgent
  one); the row shows steps done ("3/4") or "Step 4 of 4" in full.
- **Size:** small fix

### DEV-8 minor: the lead's conversation repeats what the checklist says, and its Decided lines have no Change

- **Area:** ui/src/agents (transcript grouping), ui/src/coordinator
- **Steps:** 1. Open the Plan task and read its conversation.
- **Expected:** the checklist is the progress; the conversation carries the
  plan, Decided lines (each with Change, spec section 4) and notes.
- **Actual:** "Used set steps (Ovra)" four times and "New on your task's
  board" six times between the lines that matter; "Decided: the Apple button
  goes under the Google one" is plain text with no Change, so reversing it
  means typing the quote by hand.
- **Why it matters for Andrii:** words that cost a second each time; the
  decisions he would overrule are the ones without a button.
- **Suggested fix:** hide `set_steps` calls (the checklist already shows
  them) and fold "New on your task's board" into one line; render a lead's
  "Decided:" line with the same Change as the Coordinator's.
- **Size:** small fix

### DEV-9 minor: the task list grows rows that then vanish

- **Area:** ui/src/list
- **Steps:** 1. On `monorepo`, send five tasks in a row from the box.
  2. Read the list every 0.7 s.
- **Expected:** one row per task, appearing once with its title.
- **Actual:** a row "New task | Working" appears and disappears twice, and
  a part ("Plan part: add the Apple butt...") shows as a top-level task row
  for a moment (`60-five-tasks.png`, walk 7). Rows also hop between Working
  and Needs you as expected.
- **Why it matters for Andrii:** with four agents running he clicks the row
  he sees; a row that turns into a different one under the pointer opens the
  wrong thing.
- **Suggested fix:** hold a new task's row until it has a title (or show the
  person's words), and never list a session that has a lead as its own row.
- **Size:** small fix

### DEV-10 polish: the checklist overlaps the conversation, and two decision bars disagree

- **Area:** ui/src/shell (task page), ui/src/review
- **Steps:** 1. Open the Plan task and scroll. 2. On the Fix task, open a
  part in the side.
- **Expected:** the checklist sits in the conversation column; one decision
  bar per screen.
- **Actual:** the checklist starts at the page's left edge (x 304) while the
  conversation starts at x 484, and lines scroll under it half visible
  (`33-after-answer.png`). With a part open in the side, the centre bar says
  "Show changes · 3" and the side bar says "Keep changes" at the same time
  (walk 3, `26-after-send.png`).
- **Why it matters for Andrii:** small, but every screen read twice.
- **Suggested fix:** align the checklist with the column and give it a
  background; show only one bar (the side's while it is open).
- **Size:** small fix

## What worked well

- Typing three tasks back to back from the box with Ctrl+Enter: focus stays
  in the box, about 0.4 s each, no dialog.
- The parts did not ask him anything directly: their question reached him
  as one gathered question from the lead, with a recommendation preselected
  and "Send 1 answer".
- Mod+Shift+D walks the unread changes part by part, and the expanded side
  gives a wide diff with a file list; line comments work from the keyboard
  (line number, Enter, type, Ctrl+Enter).
- "Coordinator › task" in the header is clear and short; the checklist
  reads well at a glance.
- The conversation survived a reload; DOM stayed small (484 nodes with three
  tasks).
