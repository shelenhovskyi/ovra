# Marta, the developer with ADHD: new Coordinator round

Build: f0296d7, headless, Chromium (Playwright 1.63), 1440x900.
Scope: the Coordinator as a partner, Decides (Asks you / Balanced / On its
own), task steps checklist and "n/4" on the row, breadcrumbs, parts asking
their lead, settings request cards, Needs you, coming back after a break
(reload, tab hidden 40 min, switching tasks), the side panel. Fixtures:
`small`, fake agent ("Plan ..." task, plus "Fix the typo ...", "Tidy up ...",
"Broken ..."). Nine scripted walks.

## Summary

Marta can hand off three tasks, leave and come back: after a reload she lands
on the Coordinator with "These wait for you" at the top, and one press
("Send 1 answer", the recommended option already picked) answers the lead's
gathered question. Rows stayed in place and focus stayed in her box while
agents worked. The costly problems are what she cannot see and what she has
to decide twice. In "Asks you" mode a task that waits for her Start shows up
nowhere in Needs you. Two parts ask for the same site, and the second card
still asks after she applied it. Her half-typed reply in a task is gone after
a reload. The row's "4/4" reads as "finished" while the task still waits for
her, and a kept task keeps a spinning step. The flow feels calm, but status
words and glyphs disagree with each other often enough that she has to read
instead of scan.

## Findings

### ADHD-1 major: In "Asks you" mode, a task waiting for her Start is not in Needs you

- **Area:** ui/src/coordinator (Page, waits.ts), ui/src/needs
- **Steps:** 1. In the Coordinator header pick Decides: Asks you. 2. Send
  "Plan and add Sign in with Apple". 3. The Coordinator replies "This needs a
  task. Shall I start it? [Start]". 4. Get pulled away: reload the window.
- **Expected:** The proposal counts as something that needs her: in the title
  bar's "Needs you", as a row in the list and in "These wait for you", with
  Start and Not now (as the spec's table says), in her own words.
- **Actual:** The title bar has no "Needs you" chip, the task list is empty
  and there is no "These wait for you" block. The only trace is a small Start
  button in the middle of the conversation (`adhd-1-proposal-after-reload.png`;
  log: banner text "demo-app / main / Search or run / Settings"). There is no
  Not now.
- **Why it matters for Marta:** She sends a task and leaves, believing it
  runs. Hours later nothing happened, and nothing told her. This is the exact
  "set and leave" loop she uses Ovra for.
- **Suggested fix:** Make an open proposal a Need (kind "start") so it shows
  in the count, the list ("Waits to start") and the waits block with Start /
  Not now. Alternative: if the person leaves the window with a proposal open,
  put it first in "While you were away".
- **Size:** flow change

### ADHD-2 major: Two parts ask for the same site; after Apply the second card still asks

- **Area:** crates/core/src/orchestration (lead gathering, ADR 0027), ui/src/agents (NeedsCards), ui/src/coordinator (WaitRow)
- **Steps:** 1. Start "Plan and add Sign in with Apple". 2. Open the task:
  two cards "The sign-in check calls Apple's server. Network: allow
  appleid.apple.com" (apple-button, apple-server). 3. Press Apply on the first.
- **Expected:** One card for one decision: the lead gathers identical requests
  from its parts. At least, once the host is allowed, the other request
  resolves by itself ("Applied") and its card goes away.
- **Actual:** Apply calls `netproxy.set_allowlist` with appleid.apple.com for
  the whole project, then the second card stays and asks for the same host
  again (`adhd-2-same-site-after-apply.png`). On the Coordinator page the two
  rows read the same, "The sign-in check calls Apple's server. Reply", and
  show the reason, not what she grants. She cannot tell them apart without
  opening each one.
- **Why it matters for Marta:** She decides the same thing twice and wonders
  if the first press worked. If she presses Not now on the "second" one, a
  part is told no for a host that is already allowed.
- **Suggested fix:** Before showing a settings card, drop changes that are
  already in effect and answer that part "Applied" automatically. Merge
  identical pending changes from one task into one card ("apple-button,
  apple-server"). In the Coordinator row, lead with the change ("Allow
  appleid.apple.com") and put the reason in the expanded part.
- **Size:** small fix (auto-resolve already-applied requests and merge the
  duplicate rows)

### ADHD-3 major: A half-typed reply in a task is lost on reload

- **Area:** ui/src/task (open-task.svelte.ts, Composer)
- **Steps:** 1. Open the Plan task. 2. Type "make sure the button is" into
  "Message the agent". 3. Reload, or the app restarts. 4. Open the task again.
- **Expected:** The draft is still there, as in the Coordinator box, whose
  draft survives a reload and shows "Draft kept" under Coordinator.
- **Actual:** The task box is empty (log: `task draft after reload: ""`). A
  draft does survive switching to another task and back, but it lives only in
  memory.
- **Why it matters for Marta:** Her persona file says it directly: she
  switches away mid-sentence and expects the text to be there. The two boxes
  behave differently, so she cannot learn which one is safe.
- **Suggested fix:** Save task drafts the way the Coordinator thread saves its
  draft (per task id, cleared on send) and show the same "Draft kept" on the
  task row.
- **Size:** small fix

### ADHD-4 major: "4/4" on the row reads as finished while the task still waits; a kept task keeps a spinning step

- **Area:** ui/src/home/cards.ts (`stepsDone`), ui/src/task/Steps.svelte
- **Steps:** 1. Start the Plan task. 2. Look at the row while its question and
  two settings cards wait for her. 3. Answer everything and press Keep all 2.
- **Expected:** The row's count says how much is done (spec: "2/4" with a
  glyph), so "4/4" means finished. When the task is kept or stopped, its
  checklist stops moving.
- **Actual:** `stepsDone` returns the index of the current step, so the row
  says "4/4" while step 4 is "now" and three items wait for her. After Keep
  the header says "Kept", the row still says "4/4", and "Test the whole
  sign-in" keeps its spinning glyph (`adhd-4-kept-still-4of4-spinning.png`).
- **Why it matters for Marta:** She scans numbers and glyphs. "4/4" next to a
  task looks done, so she skips it. A spinner on a finished task is motion
  that pulls her eye with nothing to do.
- **Suggested fix:** Count done steps ("3/4"), or show nothing once all are
  done. When the task is kept, discarded or stopped, show unfinished steps
  as plain (no spinner), or mark the open "now" step done on Keep.
- **Size:** small fix

### ADHD-5 minor: One task, three state words on one screen; "Asks you" means two things

- **Area:** ui/src/coordinator (waits.ts `wordOf`, TaskLine), ui/src/kit/status
- **Steps:** 1. Start the Plan task (Balanced). 2. Wait for the gathered
  question. 3. Look at the Coordinator page.
- **Expected:** One word for the task's most urgent state, the same in the
  row, the "Started a task" line and "These wait for you". The Decides
  control uses a word that no task state uses.
- **Actual:** The row says "Asks you" (with a "?" glyph), the Started line
  says "Asks you", and the waits list three lines above says "Ready for
  review" for the same task (`adhd-5-state-words.png`). The waits row takes
  the review word even though a question waits. The header control 300 px
  away also says "Asks you", as one of the Decides options.
- **Why it matters for Marta:** She trusts the one bold word. Two different
  words make her open the task to find out which is true. "Asks you" as a
  setting looks like a status badge.
- **Suggested fix:** Order a task's needs in `wordOf` as the row does
  (question or approval before review). Rename the Decides option, for
  example "Asks first".
- **Size:** small fix

### ADHD-6 minor: "Ready for review" is a blue filled check, and its word shows only on hover or select

- **Area:** ui/src/list (Row), ui/src/kit/status
- **Steps:** 1. Start "Fix the typo in the README" and "Tidy up the CSS of
  the header". 2. When both are ready for review, reload.
- **Expected:** A glyph that means "your turn", or the word shown on every
  row in Needs you.
- **Actual:** Both rows show a blue filled check and no word. The word
  "Ready for review" appears only on the selected row (out-2 `04-after-reload`
  vs `03-typo-task`). The Coordinator's Started lines use the same check.
- **Why it matters for Marta:** A check mark means "done" at a glance, so
  she leaves work unreviewed. The rows sit under "Needs you", but she reads
  the glyph, not the heading.
- **Suggested fix:** Use a glyph for review that does not read as done (an
  eye, or a dot in the review colour), or always show the short word on
  rows under Needs you.
- **Size:** small fix

### ADHD-7 minor: After she decides, her decision leaves no visible trace and offers no Undo

- **Area:** ui/src/coordinator (Questions, WaitRow), ui/src/agents (NeedsCards), ui/src/review (DecisionBar)
- **Steps:** 1. On the Coordinator page press "Send 1 answer" (Website and
  phone app). 2. Open a settings row and press Apply. 3. In the task, press
  Not now on the other card. 4. Keep all 2.
- **Expected:** One short line where the card was: "You: Website and phone
  app", "Allowed appleid.apple.com (Settings > Network). Undo", "Kept into
  main. Undo".
- **Actual:** Each card vanishes and focus falls to `<body>` (log: `focus
  after send: BODY`). The task conversation never shows her answer. After
  Keep the only confirmation is "You kept apple-button and apple-server" at
  the end of a grey line of events. Undo is hidden in More. The lead's own
  "Decided:" lines in the task have no Change.
- **Why it matters for Marta:** She forgets what she answered a minute ago,
  and she acts fast and wants to undo when she is wrong. Without a trace she
  re-checks Settings or the files by hand.
- **Suggested fix:** Option A: replace the decided card with a one-line
  receipt (her choice, where it went, Undo for reversible ones) that stays
  until she moves on. Option B: add "You answered / You allowed" lines to the
  task conversation, and give the lead's Decided lines the same Change as the
  Coordinator's. In both, move focus to the next card or back to the box.
- **Size:** flow change

### ADHD-8 minor: "Show changes · 2" shows one part; Keep appears only after she finds the second chip

- **Area:** ui/src/review (DecisionBar, side Changes tab)
- **Steps:** 1. With both parts ready, open the task. 2. Press "Show changes ·
  2". 3. The side panel shows apple-button's SIGN_IN.md. 4. Look for Keep.
- **Expected:** After Show changes she can keep the work or ask for changes
  in one more press, or the panel walks her to the next part.
- **Actual:** The bar still says "Show changes · 2". "Keep all 2" appears
  only after she clicks the apple-server chip at the top of the side panel.
  From reload to kept took 9 presses: 5 to clear the questions, then 4 for
  the review.
- **Why it matters for Marta:** She has to hunt for the next step. A button
  that stays the same after she pressed it reads as "nothing happened".
- **Suggested fix:** After the first part is shown, change the bar to "Next
  part" or move to the next unseen part on its own. Or offer "Keep all 2"
  once every file was on screen in either part.
- **Size:** small fix

### ADHD-9 minor: The task conversation is a stream of internal events

- **Area:** ui/src/agents (steps.ts folding, Transcript)
- **Steps:** 1. Open the Plan task after the parts finished.
- **Expected:** The lead's plan, its Decided lines, her questions and the
  results. The checklist already shows step changes.
- **Actual:** Grey lines such as "New on your task's board" (up to four in
  one line), "Used set steps (Ovra) twice", and "Part apple-server ended its
  turn without asking for review" right after "Part apple-server asked for
  review" (out-8 `06-after-keep`). The checklist is sticky, and the
  conversation slides under it half transparent.
- **Why it matters for Marta:** She scans, and every grey line is one more
  thing to rule out. The contradiction about review makes her doubt the
  state.
- **Suggested fix:** Hide `set_steps` tool lines (the checklist shows
  them). Fold board deliveries the lead consumed into nothing. Drop "ended
  its turn without asking for review" when that part has an open review.
  Give the sticky checklist an opaque background.
- **Size:** small fix

### ADHD-10 minor: "While you were away" appears only after a hidden tab, not after a reload or restart

- **Area:** ui/src/coordinator/Page.svelte (`visibility`, `away`)
- **Steps:** 1. Start two tasks. 2a. Hide the tab for 40 minutes (simulated)
  and come back. 2b. Or close and reopen the window or reload.
- **Expected:** The same summary either way: "While you were away (40
  minutes): 1 done, 2 need you".
- **Actual:** 2a shows "While you were away (40 minutes): 2 need you. These
  wait for you:" (good). 2b shows only "These wait for you:". `leftAt` lives
  in memory and is set only on `visibilitychange`, so overnight breaks and
  restarts, Marta's most common breaks, get no summary of what finished. The
  "2 need you" also repeats the title bar's count (glossary, "Say each thing
  once").
- **Why it matters for Marta:** "What happened while I was gone" is the
  first question after every break, not only after a hidden tab.
- **Suggested fix:** Persist the last-seen time per project
  (localStorage) and use it on load. Drop the count from the away line and
  keep what finished or stopped.
- **Size:** small fix

## What worked well

- After a reload she lands on the Coordinator, with "These wait for you" at
  the top and the recommended answer already picked. "Send 1 answer" is one
  press.
- Rows kept their place while three tasks ran (y positions sampled every
  500 ms for 6 s did not move inside a section), and focus stayed in her box
  the whole time.
- The Coordinator draft survives task switches and a reload, and the list
  says "Draft kept". The quick box (Alt+N in the browser) keeps its text
  after Escape.
- The breadcrumb "Coordinator > task" and the checklist at the top of the
  task page tell her where she is without reading the conversation.
- The Decides tooltip is one clear sentence ("Asks before it starts a task;
  you answer the tasks' questions and keep their work").

Also noted, not ranked: in On its own mode a failed "Broken ..." task ends
with "Could not continue ...: it runs with Bypass; open it to continue it
yourself". That is a by-hand step with no button, and the same failure also
shows as a toast with "API Error: 529 Overloaded" over the task list. A
"Continue" button in that line would make it one press. The parts' "Black
or white Apple button?" never reached her because the scripted lead does not
answer it; that is a script limit, not a finding.
