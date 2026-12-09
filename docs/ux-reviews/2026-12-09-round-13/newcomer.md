# Newcomer (Nadia): round 13

Build: 919fa5d (dev), headless, Chromium (Playwright revision 1243), 1440x900 and 1280x800.
Scope: brief items 1 (agent tree in the task list), 3 (message capsule, times, Edit),
4 (Skip on question cards), 5 (While you were away), 6 (Plan page); item 2 (rail marks)
in passing. Fixtures: small (seeded). Fake agent recipes: "Write the notes", "Split ...",
"Todo check ...", "Broken ...", "Plan and add Sign in with Apple", "[PLAN ...]" labels.
11 script runs; screenshots in `/mnt/project-files/ovra/ux-round-13/newcomer/`.

## Summary

Nadia could start tasks, read the agent tree, react to and copy messages, skip a question
and see what happened while she was away, but two of the new flows went wrong in ways she
cannot recover from alone: editing her own Coordinator line started a second task, and
"Look" on an eight-part task did nothing (a page error). The agent tree is calm in shape,
but every agent shows the same blue check, so she cannot tell finished from waiting
without hovering; counts of questions disagree between Needs you and the task. The new
capsule, the "40m ago" times and the fold chevron felt familiar and quiet.

Not reached: finished agents stepping back and "+N more"/"Show less". No agent ever
finished: the three-part task's "Show changes" opened one part's Changes with only
"Mark as read" and no Keep, and the eight-part task's Look failed (NEW-2).

## Findings

### NEW-1 major: Editing her Coordinator line that started a task starts a second task

- **Area:** ui/src/coordinator/Page.svelte (edit of a "you" line), crates/core orchestration (`coordinator.edit`)
- **Screen / size:** Coordinator page, 1440x900.
- **Steps:** 1. Send "Split the settings work"; the task starts with 8 agents. 2. Hover her
  line, press Edit (pencil in the capsule), add " into small parts", press Enter.
- **Expected:** she is fixing the request that already runs, so the running task takes the
  new words, or Ovra asks once whether to change that task or start another one.
- **Actual:** the bubble now reads "Split the settings work into small parts · edited",
  the task line under it still says "Split the settings work", and a second task appears
  in the list and the conversation with 3 more agents (docs, tests, lint); "Needs you"
  goes from 1 to 2. The new task is titled `<ovra-note>` (`NEW-1-edit-starts-second-task.png`).
  The fake Coordinator starts a task for any message, so the title is partly the fake's
  echo. The bigger issue is in Ovra: the edit becomes a new Coordinator turn, and
  nothing on screen says which task it changes. A title should never show the tag.
- **Why it matters for Nadia:** she reads "Edit" literally, as in a chat app. Now two
  tasks work on the same request at once and she does not know which one to stop.
- **Suggested fix:** strip Ovra's note tags from task titles (small, core naming).
  **Size:** flow change. A) When the line already started a task, Edit asks once, in
  the field: "Change the running task" (sent to that task's lead as an edit) or "Start
  a new task". B) Lines that started a task take no Edit. Their capsule offers
  "Tell the task", which opens the task's reply box with the old words in it.

### NEW-2 major: "Look" on an eight-part task does nothing and throws a page error

- **Area:** ui/src/review (ReadyCard.svelte opening the side's Changes), the each-block that
  throws is in the shared StatusGlyph chunk.
- **Screen / size:** Task page of "Split the settings work", 1440x900 and 1280x800 (same result).
- **Steps:** 1. Send "Split the settings work" to the Coordinator. 2. Open the task from the
  list. 3. Press "Look" on "Ready to look at · 8 checks pass · 8 files".
- **Expected:** the changes open beside the task, as they do for the three-part task
  ("Show changes" opens Changes with the diff).
- **Actual:** nothing moves on screen; session.log has
  `pageerror https://svelte.dev/e/each_key_duplicate` at the moment of the click, in both
  runs (`NEW-2-look-does-nothing-8-parts.png`). All eight fake parts write `NOTES.md`,
  which is a likely duplicate key. Real parts can also touch the same file.
- **Why it matters for Nadia:** the only blue button on the task does nothing and says
  nothing. She cannot see or keep the work. I did not test the Coordinator dock's
  "Show changes · 8" as a workaround.
- **Suggested fix:** key the list by part and path, not by path alone, and add an e2e
  check that Look on a split task whose parts edit one file opens Changes.
  **Size:** small fix.

### NEW-3 major: Every agent under a task wears the same blue check; which one waits is only in a tooltip

- **Area:** ui/src/list/AgentRows.svelte (glyph only, word visually hidden), ui/src/kit/status.ts
- **Screen / size:** task list, 1280x800 (`NEW-3-agent-tree-1280.png`), also 1440x900.
- **Steps:** 1. Send "Write the notes", then "Split the settings work". 2. Look at the list.
- **Expected:** at a glance she can tell which agents wait for her and which are done.
- **Actual:** 2 task rows plus 11 agent rows (28 px each) fill the list. The tasks and
  all 11 agents show the same filled blue check, which to her means "done". The state,
  "Ready for review", is only in the native tooltip. At 1280 all 8 split names are cut
  ("customer-portal-notification-..."). At 1440, 7 of 8 are cut. The same 8 names are
  listed again in the task's conversation, and "Write the notes" appears 3 times on the
  Coordinator page.
- **Why it matters for Nadia:** "Needs you · 2" sits on top, but nothing in the list
  says which of the 13 rows needs her. She hovers each one, or opens them one by one.
- **Suggested fix:** **Size:** flow change. A) Agents that wait show their word in the
  row ("docs · Ready for review"), as the selected task row does, and the glyph stays
  for working ones only. B) When all of a task's agents are in one state, fold them by
  default into one line ("8 agents · ready for review"). The chevron still unfolds them.

### NEW-4 minor: Question counts disagree, and the report's own question has no Skip

- **Area:** ui/src/needs/rows.ts (count), ui/src/task/AskCards.svelte and the report's question card
- **Screen / size:** Task "Todo check of bug 12" and the Needs you popover, 1440x900 (`NEW-4-question-counts.png`).
- **Steps:** 1. Send "Todo check of bug 12". 2. Open the task. 3. Open Needs you in the top bar.
- **Expected:** one count of the questions that wait, and a Skip on each, as the brief promises.
- **Actual:** the popover says "1 question" above two "Asks:" rows (Sign in, Which system).
  The task shows "Needs you · 1 question" with a card numbered 1 ("How should the cause be
  proven?") and two more cards below it numbered 1 and 2. That first card has no Skip,
  only a reply arrow, and it is missing from the popover. After one Skip it moves down
  into the numbered cards and gets a Skip.
- **Why it matters for Nadia:** she counts what is left. "1" next to three questions,
  and two cards numbered "1", make her think she missed something.
- **Suggested fix:** count every question the popover lists (or list every one it
  counts), number the cards in one series, and add the quiet Skip to the report's card.
  **Size:** small fix.

### NEW-5 minor: "While you were away" repeats a line already on screen three times and does not say what happened

- **Area:** ui/src/coordinator/Page.svelte (`awayLine`), ui/src/coordinator/report.ts
- **Screen / size:** Coordinator page, 1440x900, after a 40 min break (page clock, `document.hidden`) (`NEW-5-away-repeats.png`).
- **Steps:** 1. Ask a question. 2. Leave the window. 3. Meanwhile "Broken build needs a fix"
  fails and "Write the notes" becomes ready. 4. Come back after 40 min.
- **Expected:** one short block saying what changed: "Broken build needs a fix: failed,
  the servers were busy" and "Write the notes: ready for you".
- **Actual:** "While you were away · 40 min" is grey caption text, followed by
  "Broken build needs a fix" with a small red icon. The same task line is already in the
  conversation twice above it and in the dock ("1 of 2 · Failed"), and a toast says it
  too, so it shows 5 times. The block has no word "Failed" and no reason (the reason is
  only in the toast). "Write the notes", which became ready meanwhile, is not in the block.
- **Why it matters for Nadia:** the block meant to catch her up is the vaguest copy of
  the line. She reads the toast instead.
- **Suggested fix:** show the state word and the one-line outcome in the block, list what
  became ready as well, and fold the earlier copies of the same task line into it.
  **Size:** small fix.

### NEW-6 minor: A setting for all tasks hides in one task's right-click menu

- **Area:** ui/src/list/List.svelte (row menu), ui/src/agents/prefs.svelte.ts
- **Screen / size:** task list, 1280x800.
- **Steps:** 1. Right-click "Write the notes". 2. Choose "Open agents in the middle".
  3. Press "docs" under it, then an agent of another task.
- **Expected:** a choice in a task's menu changes that task.
- **Actual:** it changes every task (one stored preference). Right-click is the only place
  to set it, and Nadia uses the mouse but rarely the right button. Opened in the middle,
  the agent's page is titled "Write the docs notes." while the list says "docs".
- **Why it matters for Nadia:** she tries it on one task and later wonders why every
  agent of every task opens differently.
- **Suggested fix:** words that say the scope ("Open every task's agents in the middle"),
  plus the same choice in Settings, and the agent's name as its page title.
  **Size:** small fix.

### NEW-7 minor: The edit field opens half under the header and looks like a selection

- **Area:** ui/src/agents/EditSent.svelte, ui/src/agents/Transcript.svelte (scroll on edit)
- **Screen / size:** task "Todo check of bug 12", 1440x900; Coordinator page, 1440x900.
- **Steps:** 1. In a task with a few lines and question cards, hover her first message.
  2. Press Edit.
- **Expected:** the field opens in full view, looks like a text box, and has room around the words.
- **Actual:** the bubble grows downwards while the view stays pinned to the bottom, so its
  first line sits under the task header, cut in half. The field is a 1 px outline tight
  around the words with no padding, which reads as selected text. Save and Cancel are clear.
- **Why it matters for Nadia:** she cannot see what she is changing.
- **Suggested fix:** scroll the field into view (`block: "nearest"`) when it opens, and
  give it the composer's padding and edge. **Size:** small fix.

### NEW-8 minor: Plan page: "No tasks here yet" while a task runs, and "Change" opens the plan

- **Area:** ui/src/coordinator/memory/PlanLine.svelte, ui/src/coordinator/Page.svelte (planned line, `Change`)
- **Screen / size:** Plan page, 1440x900 and 1280x800.
- **Steps:** 1. Set a plan of 3 stops (fake "[PLAN ...]" labels) while "Plan and add Sign
  in with Apple" runs. 2. Press "Plan" in the Coordinator header.
- **Expected:** the current stop shows the task that is running, and the last stop is named.
- **Actual:** the metro line reads well. The current stop "Server check" says "No tasks here
  yet." while the project's only task (and its 2 agents) is running. The last stop is just
  "Goal", with the goal's name ("Ship sign in") far above it. Each plan line in the
  conversation ends with a bold "Change", but it only opens the plan page. The stops were
  set by fake labels, so the stop-to-task link may be the fake's limit; the empty text is
  still what she sees.
- **Why it matters for Nadia:** "No tasks here yet" next to a running task reads as
  "nothing is happening".
- **Suggested fix:** for a stop with no linked task while tasks run, say so ("Not linked
  to a task"), or leave the line out. Name the last stop with the goal. Use "Open plan"
  for the link. **Size:** small fix.

### NEW-9 polish: The rail's dot on Agents has no words for a sighted person

- **Area:** ui/src/side/Side.svelte (rail button `title` is set only in icons-only mode)
- **Screen / size:** task page, 1440x900.
- **Steps:** 1. Open a task whose agents wait. 2. Hover the Agents tab with its orange dot.
- **Expected:** the tooltip says what the dot means ("An agent waits for you").
- **Actual:** no tooltip. The words ("Agents, an agent waits for you") exist only as hidden
  screen-reader text. The panel button in the task header also shows a bare "8".
- **Why it matters for Nadia:** the guide does not mention the dots, and she cannot learn
  what they mean from the screen.
- **Suggested fix:** always set `title` to the mark's words when a mark is shown.
  **Size:** small fix.

### NEW-10 polish: "Skipped" looks like an answer she chose

- **Area:** ui/src/task/AskCards.svelte, the answered-card view
- **Screen / size:** task page, 1440x900.
- **Steps:** 1. Press Skip on "Sign in to the dev account...".
- **Expected:** a quiet note that she skipped it, with a way back while the agent has not moved on.
- **Actual:** the question becomes a right-side bubble holding a pressed chip "✓ Skipped",
  the same look as a chosen answer, with no undo. Skip (53x28 px, grey text, no edge) sits
  at the card's top right in the task but next to the answers in Needs you.
- **Why it matters for Nadia:** she pressed it to try it and now thinks she answered.
- **Suggested fix:** show "Skipped" as plain grey text without the check, keep Skip in
  the same place in both views, and offer Undo for a few seconds. **Size:** small fix.

## What worked well

- The message capsule appears only on hover (96x36 px over the top right corner) and
  never covered words. It has React, Reply and Copy, plus Edit on her own lines, the
  same set as in chat apps she knows.
- Times under messages ("now", "40m ago", "now · edited") are quiet and correct after
  a 40 min clock jump.
- The fold chevron (14x16 px, "Fold agents" tooltip) folded 8 agents to none. Right
  arrow on the focused row opened them again, and the fold persists.
- Skip worked in one press, and the agent went on at once ("Thanks: the check goes on").
- The plan's metro line on the Plan page is calm and readable at both sizes.
