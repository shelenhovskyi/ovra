# Nadia, the newcomer: Coordinator round (2026-12-04)

Build: f0296d7, headless, Chromium 158.0.8127.88, 1440x900 (one walk at 1280x720).
Scope: the Coordinator as a partner (answers, starts tasks, reports), the
Decides control (Asks you / Balanced / On its own), the task steps checklist,
breadcrumbs, parts asking their lead (ADR 0027), settings request cards, Needs
you, coming back after a reload, the side panel (Parts, Changes, Terminal).
Fixtures: `small` (seeded), scripted fake agent. Seven script runs; screenshots
in `/mnt/project-files/ovra/ux-coordinator-2026-12-04/newcomer/`.

## Summary

Nadia could do the whole job: she asked a question, set the "Plan and add Sign
in with Apple" task, answered the one gathered question, allowed the website and
kept the work, and the Coordinator reported "Kept, 1 file now in the project" in
plain words. What cost her most was being asked the same thing twice (two
identical network cards, the second still there after she applied the first),
the same state shown with three different words ("Asks you", "Ready for review"
and a "?" glyph, with "Asks you" also being a setting's name), and a
conversation that reads out of order and drops her own answers. Progress
signals also mislead her: the row says "4/4" while step 4 is still running, the
step never finishes after Keep, and the task page is full of internal words
("Used set steps (Ovra)", "New on your task's board", part names).

## Findings

### NEW-1 major: The same "allow appleid.apple.com" request comes twice and stays after it was applied

- **Area:** crates/core/src/orchestration (settings requests on the task's board), ui/src/agents (request cards)
- **Steps:** 1. On the Coordinator page send "Plan and add Sign in with Apple". 2. Open the task from the Tasks list. 3. Press Apply on the first "Network: allow appleid.apple.com" card.
- **Expected:** one card per change. Two parts asking for the same site get one card (ADR 0027: the lead gathers what the parts need). Once the site is allowed, every request for it is settled.
- **Actual:** two identical cards, "The sign-in check calls Apple's server. Network: allow appleid.apple.com", one tagged `apple-button` and one `apple-server` (`05-task-page.png`). After Apply on the first, the second card is still there with its own Apply (`13-after-apply.png`, log: "apply buttons before: 2", "after first apply: 1"). On the Coordinator page the same request shows as two rows of the same sentence (`04-plan-started.png`). The task's header also says "Bypass" (the default for new projects, ADR 0024). At Bypass, commands run outside the sandbox, so as far as I can tell from the ADR the allow-list may not limit them anyway.
- **Why it matters for Nadia:** she reads every message literally. Being asked twice makes her think her first Apply did not work, so she applies again. The red text ("Agents' commands can then send and fetch data there") scares her twice for one decision.
- **Suggested fix:** when a settings change is applied, settle every open request for the same change in the project. When a second request matches one that is still open, attach it to that card ("2 parts need this") instead of adding a card. Separately, decide what a network request means at Bypass. Options: answer it at once with "already allowed at Bypass", or keep the card and say the setting will matter only when the task's access goes down.
- **Size:** small fix (dedupe and settle the same change); the Bypass behaviour is a flow change.

### NEW-2 major: One state, three words, and "Asks you" means two different things

- **Area:** ui/src/coordinator (wait list, Decides), ui/src/shell (task row), ui/src/task (header state)
- **Steps:** 1. Start the Plan task in Balanced. 2. Look at the Tasks list, the Coordinator page and the task header while one question and the network cards wait.
- **Expected:** one word for "this task waits for you, and here is why", used in every place, and never also used as the name of a setting.
- **Actual:** the row says "Asks you" with a "?" glyph. The Coordinator's "These wait for you" list says "Ready for review" for the same task at the same moment. The "Started a task" line shows only the "?" glyph (`33-alone.png`, `04-plan-started.png`). "Ready for review" appears while the lead is still on step 4 and a question is still open. "Asks you" is also the first option of the Decides control in the header, a few centimetres away.
- **Why it matters for Nadia:** she cannot tell whether she has to answer something or approve something. "Ready for review" makes her think the work is finished, so she starts reviewing half-done work. Because "Asks you" names both a task state and a mode, she assumes the mode she picked made the task wait.
- **Suggested fix:** pick one word per state for the row, the wait list and the header, and show "Ready for review" only when nothing else waits and the lead has finished. Rename the Decides option so it cannot be read as a state, for example "Ask me first / Balanced / On its own".
- **Size:** small fix (words and one condition).

### NEW-3 major: The Coordinator conversation reads out of order

- **Area:** ui/src/coordinator (Page.svelte)
- **Steps:** 1. Ask "What does this project do?". 2. Send "Plan and add Sign in with Apple". 3. Wait for the questions. 4. In Asks you mode, start a second task, switch to On its own and send the Plan task again.
- **Expected:** a chat in time order, as in any chat app. What waits for her appears after the message that caused it, or in one fixed place that is clearly not part of the conversation.
- **Actual:** the "These wait for you" block and the question rows are inserted above her own "Plan and add Sign in with Apple" bubble and its "Started a task" line (`04-plan-started.png`, `11-row-hover.png`). In the longer walk the block moves between messages (`33-alone.png`: it sits between "Started a task: Add a dark mode switch" and the next "You" message, and lists questions from a task that started later).
- **Why it matters for Nadia:** she reads top to bottom. A question shown above the request that caused it looks like it came from nowhere, or from an earlier request.
- **Suggested fix:** pin the wait list as its own section above the reply box (or in the header), outside the timeline. Or keep it in the timeline but always as the newest entry, after the last message.
- **Size:** flow change (where the wait list lives).

### NEW-4 major: Step progress says done when it is not, and never finishes

- **Area:** ui/src/task (Steps.svelte), ui/src/shell (row count), crates/core/src/orchestration (step state when the task ends)
- **Steps:** 1. Start the Plan task. 2. Look at the row: "4/4". 3. Open the task: steps 1 to 3 done, "Test the whole sign-in" now. 4. Answer, apply, Show changes, Keep all 2.
- **Expected:** the row counts finished steps ("3/4") or names the step ("Step 4 of 4"). After Keep, every step is done or the list is put away. The checklist is readable on a laptop.
- **Actual:** the row says "4/4" from the moment step 4 starts. After Keep, the header says "Kept" but step 4 still has its ring and is never done (`46-kept.png`). The checklist sits 158 px to the left of the conversation column (x 326 vs 484), and text scrolls visibly under it. At 1280x720 the cards push it down to one visible line, "Read how sign-in works now" (`50-laptop-task.png`). The Coordinator's "Started a task" line shows no steps, though the spec says the task's card lists them.
- **Why it matters for Nadia:** "4/4" in the list reads as "finished", so she opens the task expecting a result and finds questions. A step that keeps running after Keep makes her think something is still happening and that she should wait.
- **Suggested fix:** show done steps over all steps ("3/4"). When the task is kept, discarded or ends, mark the remaining steps done (or drop the list). Align the checklist with the conversation column, and let it collapse to "Step 4 of 4: Test the whole sign-in" when space is short.
- **Size:** small fix.

### NEW-5 minor: Answers sent from the Coordinator page leave no trace

- **Area:** ui/src/coordinator (Questions, Page.svelte), crates/core/src/orchestration (journal lines)
- **Steps:** 1. Start the Plan task. 2. On the Coordinator page, under "These wait for you", press "Send 1 answer" (the recommended "Website and phone app" is pre-filled).
- **Expected:** a line in the conversation, "You answered: Website and phone app", so she can see what she chose and change it.
- **Actual:** the question row disappears and nothing in the conversation says what she answered (`21-after-send.png`). The Coordinator row then shows "1 new reply", but she found nothing new on the page (`23-coord-later.png`).
- **Why it matters for Nadia:** she pressed a button with an answer she did not type herself. Now there is no record of it, and she worries she sent the wrong thing.
- **Suggested fix:** add a journal line "You answered <task>: <question> - <answer>" with Change. Point "new reply" at the line it counts, or do not count lines she just caused herself.
- **Size:** small fix.

### NEW-6 minor: The task page shows internal plumbing instead of plain words

- **Area:** ui/src/agents (Transcript, steps.ts folding), ui/src/task
- **Steps:** 1. Open the Plan task and scroll its conversation.
- **Expected:** the lead's plan, its Decided lines and short notes (spec section 6), with tool calls folded away.
- **Actual:** "Used set steps (Ovra)" appears four times. Folded rows repeat "New on your task's board" up to five times in one row. "Part apple-button ended its turn without asking for review", "Started part apple-button, started part apple-server" and "You kept apple-button and apple-server" (`22-after-apply-all.png`, `46-kept.png`) also appear. The parts' own question to the lead ("Black or white Apple button?") does not show at all, so she never learns which colour was chosen.
- **Why it matters for Nadia:** "board", "turn", "set steps" and slug names like `apple-button` are words she has never seen. She cannot find the one decision she would care about (the button colour).
- **Suggested fix:** hide `set_steps` calls (the checklist already shows them). Fold board notices into one plain line ("The parts asked 1 question; the lead answered: black button"). Show the parts by their plan line ("the Apple button") rather than their slug.
- **Size:** small fix.

### NEW-7 minor: The Decides control has no visible label, and its meaning is only in tooltips

- **Area:** ui/src/coordinator (Page.svelte header)
- **Steps:** 1. Open a project. 2. Look at the header: "Asks you Balanced On its own".
- **Expected:** a short visible label ("Decides:") so the three words read as one setting. The words alone should say what changes.
- **Actual:** the label "Decides" is only `aria-label`. The meanings ("Asks before it starts a task...", "Also takes its recommendation after 30 minutes...") are only `title` tooltips (log lines 64-71 of run 2). In the 1440 px header the three words float next to "..." and Files with nothing to tie them together (`02-coordinator-page.png`). I never saw a "Decided:" line with Change on the Coordinator page in any of the three modes. The lead's Decided lines on the task page offer "Reply", not Change.
- **Why it matters for Nadia:** she does not know these are options for how much the Coordinator decides. "On its own" next to her project sounds like an access level, and "Balanced" sounds like a model setting.
- **Suggested fix:** show the label "Decides" before the chips (one word, already the accessible name). Give the lead's Decided lines the same Change action as the Coordinator's.
- **Size:** small fix.

### NEW-8 minor: In Asks you mode, "Shall I start it?" offers only Start, next to another Start

- **Area:** ui/src/coordinator (Page.svelte, Box.svelte)
- **Steps:** 1. Pick "Asks you". 2. Send "Add a dark mode switch to the settings page".
- **Expected:** "Start" and "Not now", as the spec's table says, and a way to see afterwards that she said yes.
- **Actual:** "This needs a task. Shall I start it?" has a single small "Start" button, and the reply box's main button also says "Start" (`31-asks-after.png`, log: "start buttons: 2"). There is no way to say no except to ignore it. After pressing it, the question stays with its button gone and no "You started it" line.
- **Why it matters for Nadia:** two "Start" buttons on one screen, and she cannot tell which one starts the task. With no "Not now", she does not know how to decline politely.
- **Suggested fix:** add "Not now" beside Start, and after either press replace the buttons with "Started" or "Not now". Call the box's button "Send", since it also sends questions.
- **Size:** small fix.

### NEW-9 minor: Keep is hidden behind pressing "Show changes · 2" twice

- **Area:** ui/src/review (DecisionBar.svelte), ui/src/side (Changes)
- **Steps:** 1. When the Plan task is "Ready for review", press "Show changes · 2". 2. Look at the bar.
- **Expected:** after Show changes, either Keep appears or the bar says what is still to see ("1 of 2 parts seen").
- **Actual:** the first press opens the `apple-button` part, and the bar still says "Ask for changes / Show changes · 2" with no Keep. Only a second press of the same button, which opens `apple-server`, turns it into "Keep all 2" (`44-show-again.png`). After Keep, the `apple-button` chip still shows "1" and the header's changes icon "1" (`46-kept.png`).
- **Why it matters for Nadia:** "agents work, you approve" is why she installed Ovra, and the approve button does not appear after she did what the button said. A count that stays after Keep makes her doubt the Keep worked.
- **Suggested fix:** after the first press, label the button "Next part (apple-server)" or "1 of 2 seen". Clear the part counts when the work is kept.
- **Size:** small fix.

### NEW-10 minor: On the Coordinator page a settings request reads as a statement with "Reply"

- **Area:** ui/src/coordinator (WaitRow, Questions)
- **Steps:** 1. Start the Plan task. 2. On the Coordinator page look at the rows under the task's name.
- **Expected:** the folded row says what she is asked: "Allow appleid.apple.com for this task?" with Apply.
- **Actual:** the row says "The sign-in check calls Apple's server." and "Reply". The actual request (Network: allow appleid.apple.com, Apply / Not now) appears only after she opens the row (`20-reply-click.png`).
- **Why it matters for Nadia:** a sentence with no question mark does not look like something she has to act on, so she skips it, and the task waits.
- **Suggested fix:** for a settings request, lead the folded row with the change itself ("Allow appleid.apple.com?") and put the reason in smaller text. Use "Apply" or "Decide" in place of "Reply".
- **Size:** small fix.

## What worked well

- The first screens are clear: "Choose your project folder" with Recent, then
  one line ("Say what you want done...") and one box. Enter sends, as in a chat.
- Questions from the parts did go to the lead. Nadia was asked one product
  question ("Should Apple sign-in show in the phone app too...") with a
  recommended answer as the main button, which is the right amount.
- The breadcrumb "Coordinator > Plan and add Sign in with Apple" makes the way
  back obvious, and the Coordinator page remembered everything after a reload.
- The report after Keep, "Plan and add Sign in with Apple, Kept. 1 file now in
  the project.", is exactly the plain-words report she needs.
- The Activity tab says "2 steps it took without asking you. Allowed by Bypass"
  in words she understands.
