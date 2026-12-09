# Keyboard power user (Oleh): round 13

Build: 919fa5d (dev), headless, Playwright 1.63 Chromium, 1440x900.
Scope: items 1, 3, 4, 7, 8, 9 of the round-13 brief, keyboard only (agent
tree fold, message capsule with React/Reply/Copy/Edit, Skip on question
cards, Settings > Computer, Preview "Run in", Quick Look paging and video).
Items 2, 5, 6 and 10 only where they crossed these walks. Fixtures: `small`
(seeded), fake agent; one walk rewrote the fake's `ls -la` command frame to
name two real `.webm` files so Quick Look had videos to page through.

## Summary

Oleh could do every new thing without the mouse: the task row folds its
agents with Left/Right, the capsule's buttons appear when they get focus,
Edit opens a focused field that saves on Enter, Quick Look pages with the
arrows and says "2 of 3", and Run in is a plain select. What costs him is
getting there and getting back. Opening an agent beside its task leaves focus
in the list, and its message box is 33 Tabs away. Every message adds 3 or 4
Tab stops. Focus drops to `<body>` after Edit (Save or Cancel) and after Skip
in Needs you. The new parts feel finished for the mouse but only half done
for the keyboard.

### Keys per action (measured)

| Action                                           | Keys                             | Notes                                            |
| ------------------------------------------------ | -------------------------------- | ------------------------------------------------ |
| Fold / unfold a task's agents (task row focused) | 1 (Left / Right)                 | works; no hint anywhere                          |
| Task row to its first agent row                  | 1 (Down)                         | Left on an agent row does nothing                |
| Agent row: open beside, then type to it          | 1 + 33 Tab                       | palette "Agents in the side" does not move focus |
| Coordinator box to Edit on my last message       | 5 Shift+Tab (2 messages)         | 10 once a task card is in between                |
| Edit, change, save                               | Enter, type, Enter               | focus then on `<body>`                           |
| Task box to Skip on the last question            | 5 Shift+Tab                      | Skip is the first stop of its card               |
| Needs you: open to Skip                          | Enter + 4 Tab + Enter            | focus then on `<body>`                           |
| Box to a video thumbnail, open, page twice       | 7 Shift+Tab, Enter, Right, Right | good                                             |
| Palette to Settings > Computer, first control    | Ctrl+K, type, Enter, 3 Tab       | lands on Search settings                         |
| Servers view to Run in                           | Ctrl+Alt+S, 2 Tab                | good                                             |

## Findings

### KEY-1 major: opening an agent beside leaves focus in the list, and its message box is 33 Tabs away

- **Area:** ui/src/list (`List.svelte` open handler, `AgentRows.svelte`), ui/src/side
- **Screen / size:** task list + side Agents tab, 1440x900.
- **Steps:** 1. Coordinator: "Write the notes" (3 parts). 2. In the list, Down to the agent row `tests`, Enter. 3. The side opens on Agents with `tests`; press Tab until the side's message box has focus. 4. Instead, try Ctrl+K "Agents in the side", Enter.
- **Expected:** after Enter on an agent row, one key reaches what was opened (focus goes to the side's box, or a command or key moves it there), and Esc comes back to the row.
- **Actual:** focus stays on the row (the row is outlined; that part is fine). Reaching the side's box takes 33 Tabs: list foot, resize handle, the whole centre conversation (9 of them are capsule buttons), the centre's box and its 3 footer buttons, the side handle, the part picker, Hide, the side transcript and Look. The palette command "Agents in the side" runs, but focus stays on the list row. In the side's box, the first Esc hides the whole side (still open: KEY-5 of 2026-12-07). Screenshot `key-1-side-composer-after-33-tabs.png`.
- **Why it matters for Oleh:** he chose "open beside" to talk to that agent. 33 keys is the difference between using the branch and reaching for the mouse.
- **Suggested fix:** **Size:** flow change. A) Enter on an agent row opens it beside and moves focus into the side's box; Esc there returns focus to the row (and a second Esc hides the side). Space or Right only opens it and keeps focus in the list for browsing. B) Keep focus in the list and add one pane-cycling key (F6 / Shift+F6: list, centre, side), and make the "... in the side" palette commands move focus into the tab they open. Both need the side to stop closing on the first Esc in its box.

### KEY-2 major: the message capsule adds 3 to 4 Tab stops to every message

- **Area:** ui/src/agents (`MessageBar.svelte`, `Transcript.svelte`), ui/src/coordinator (`Page.svelte`)
- **Screen / size:** Coordinator page and task conversation, 1440x900.
- **Steps:** 1. Coordinator: send two questions, then "Write the notes". 2. Count the focusable elements inside the conversation log. 3. In a task, Tab from the header to the box.
- **Expected:** a message is one stop (or none). Its actions are reached from the message, the way a list's rows work, so the Tab cost does not grow with the length of the conversation.
- **Actual:** Coordinator log, 4 messages and a task card: 17 Tab stops ("Reply, Copy, Edit, React, Reply, Copy, Reply, Copy, Edit, Your reaction, React, Reply, Copy, ..."). Each of my messages has Reply, Copy, Edit; each answer has React, Reply, Copy. In the 3-message task conversation, 9 of the 33 Tabs in KEY-1 are capsule buttons. A 40-message conversation would put about 140 stops between the header and the box. The capsule does become visible on focus (opacity 1 via `:focus-within`), which is good.
- **Why it matters for Oleh:** Tab is how he crosses the window, and every chat line now taxes it. Shift+Tab from the box to the newest message is fine; anything further up is not.
- **Suggested fix:** **Size:** flow change. A) Give the capsule buttons `tabindex="-1"` and make messages one roving stop. The log takes Up/Down between messages (`li` already has `tabindex="-1"`). A focused message shows its capsule and takes E (Edit), R (Reply), C (Copy), and Tab moves into the capsule. B) One "Message actions" button per message (1 stop instead of 3 to 4) that opens the menu, plus Up in an empty box to edit your last message (as in Slack and Claude's own app). Either way, list the keys in Settings > Keyboard.

### KEY-3 major: focus drops to `<body>` after Edit (Save or Cancel) and after Skip in Needs you

- **Area:** ui/src/agents (`EditSent.svelte` callers in `Transcript.svelte`), ui/src/coordinator (`Page.svelte`), ui/src/needs (`NeedsList.svelte`)
- **Screen / size:** Coordinator page, task page, Needs you popover; 1440x900.
- **Steps:** 1. Coordinator: Shift+Tab to Edit on your message, Enter, End, type " Please be brief.", Enter. 2. Again Edit, then Esc. 3. In a task, send "Also check the README", Edit, Esc. 4. Top bar Needs you, Enter, Tab to Skip, Enter.
- **Expected:** focus goes back where it was: on the message's Edit button (or the message), and in Needs you on the next item or the popover's list.
- **Actual:** in all four cases `document.activeElement` is `<body>` (log: "after save focus: <body>", "after cancel focus: <body>", "after task edit cancel: <body>", "after needs skip focus: <body>"). The Needs you popover stays open with no focus in it. A second Esc after the Edit cancel did nothing. Screenshots `key-2-edit-saved-focus-on-body.png`, `key-3-needs-you-skip-focus-lost.png`. Skip on a task's own card does it right: focus moves to the next card.
- **Why it matters for Oleh:** after `<body>`, Tab starts from the top bar again, and his next keys go nowhere. Same class as KEY-4 of 2026-12-07, in new places.
- **Suggested fix:** **Size:** small fix. In `EditSent`'s `oncancel` / `onsave` callers, focus the message `li` (`data-entry` / `data-copy-message`) or its Edit button after the field unmounts (`tick().then(...)`). In `NeedsList.pick`, after the answer goes, focus the next item's first button, or the list when none is left.

### KEY-4 minor: the agent branch half follows tree keys: Left on an agent row does nothing, and nothing says Left/Right fold

- **Area:** ui/src/list (`Row.svelte`, `AgentRows.svelte`, `List.svelte`), ui/src/keys (Settings > Keyboard)
- **Screen / size:** task list, 1440x900.
- **Steps:** 1. "Write the notes" and "Split the work into parts" running. 2. Focus the task row, Left (folds), Right (unfolds), Down to `docs`, Left, Right.
- **Expected:** as in any tree (the persona's own checklist: "Left to parent"), Left on a child goes to its task row, and Left again folds it. The task row says it is expandable (`aria-expanded`), and the fold keys are listed somewhere.
- **Actual:** Left/Right on the task row fold and unfold, and Down/Up/Home/End walk through the agent rows: good. On an agent row, Left and Right do nothing. The task row has no `aria-expanded`. The chevron's tooltip is "Fold agents", with no key. Settings > Keyboard lists no list keys. There is no "fold all" either; with 8 parts under "Split..." the list is mostly branches. "+N more" / "Show less" could not be reached in this round (the fake's parts never finished), but they are `data-row` buttons, so the arrows should reach them.
- **Why it matters for Oleh:** he uses the list as a tree, and a Left that silently does nothing is the kind of key he notices.
- **Suggested fix:** **Size:** small fix. In `AgentRows.svelte`, on ArrowLeft focus `[data-row="<task>"]`. Put `aria-expanded={fold.open}` on the task row button in `Row.svelte`. Write "Fold agents (←)" in the chevron's tooltip, and add "Task list: ← / → fold a task's agents" to Settings > Keyboard.

### KEY-5 minor: Skip is the first Tab stop on a question card, before the answers; the report's own question card has no Skip

- **Area:** ui/src/task (`AskCards.svelte`), ui/src/agents (`NeedsCards.svelte`), ui/src/coordinator (`Questions.svelte`)
- **Screen / size:** task page, 1440x900.
- **Steps:** 1. Coordinator: "Todo check of bug 63964", open the task. 2. Tab forward into "Which system should the next check run on?". 3. Look at the report card "Needs you · 1 question: How should the cause be proven?" above it.
- **Expected:** Tab reaches the answers first (the suggested one first) and Skip last, so a quick Tab, Enter never throws a question away. Skip is on every question card, as the brief says.
- **Actual:** the order on the card is Skip, Other, iOS 27.2 (suggested), iOS 18.6. Skip comes first because it sits in the card's header. The report's question card (field "Answer in your words" + Answer) has no Skip. The same question shows Skip once it moves to the card list below. Neither `NeedsCards.svelte` nor `coordinator/Questions.svelte` has one. Screenshot `key-5-skip-before-answers.png`.
- **Why it matters for Oleh:** Enter on the first stop of a card should answer the card, not skip it.
- **Suggested fix:** **Size:** small fix. Move the Skip button after the choices in the DOM and keep its place on screen with CSS (`order` / grid area). Add the same quiet Skip to `NeedsCards.svelte` and `Questions.svelte`.

### KEY-6 minor: the React picker ignores the arrow keys

- **Area:** ui/src/agents (`ReactButton.svelte`)
- **Screen / size:** Coordinator page, 1440x900.
- **Steps:** 1. Shift+Tab to React on an answer, Enter. 2. Right, Enter.
- **Expected:** Left/Right move along the six quick reactions and More (a row of choices); Enter picks; Esc closes.
- **Actual:** focus starts on Thumbs up; Right keeps it there (log "KEY 12 ArrowRight -> Thumbs up"); Enter then reacts with Thumbs up, not the one he aimed at. Only Tab moves along the row (7 stops). After picking, focus returns to React: good.
- **Why it matters for Oleh:** in a horizontal picker, arrows are the expected keys, and pressing one that is ignored sends the wrong reaction.
- **Suggested fix:** **Size:** small fix. Add a roving `onkeydown` on `.row` / `.grid` (Left/Right, Up/Down by 8 in the grid, Home/End) and `tabindex="-1"` on all but the current emoji.

### KEY-7 minor: Settings > Computer: the Level radiogroup has no arrow keys, and the palette lands on Search, not the pane

- **Area:** ui/src/computer (`ComputerPane.svelte`), ui/src/settings
- **Screen / size:** Settings dialog, 1440x900.
- **Steps:** 1. Ctrl+K, ">computer", Enter. 2. Tab to Light, Right. 3. Space.
- **Expected:** the pane opened by name gets focus (its heading or first control). In a `role="radiogroup"`, arrows move and select, and the group is one Tab stop.
- **Actual:** focus is on "Search settings"; the first pane control is 3 Tabs away (Search, the "General" nav item, the "General" back link, then Light). Light, Balanced and Most are 3 separate Tab stops; Right on Light does nothing; Space selects. The number fields and the select work with arrows and Enter, and Esc closes Settings back to the box: good.
- **Why it matters for Oleh:** a radiogroup that announces itself as one and ignores arrows is a broken promise; 3 extra Tabs on a pane he asked for by name is noise.
- **Suggested fix:** **Size:** small fix. Arrow handling and roving `tabindex` on the `.seg` radiogroup (the same fix KEY-7 of 2026-12-07 asked for in "How it runs"). When Settings opens on a named pane, focus the pane's heading.

### KEY-8 minor: Servers view: "Run in" and "Runs in" are two selects side by side, and Tab leaves the view

- **Area:** ui/src/servers (`ServersPanel.svelte`, `ServersDock.svelte`)
- **Screen / size:** Servers view (Ctrl+Alt+S) over the centre, 1440x900; `.ovra/servers.json` with one server, "Write the notes" running (3 copies).
- **Steps:** 1. Ctrl+Alt+S. 2. Tab, Tab to Run in; Down picks "docs · Write the notes". 3. Tab on.
- **Expected:** one clear folder choice; Tab stays inside the view until Esc.
- **Actual:** Run in works well by keyboard (native select, Down changes it at once). The next stops are Start web, then a second select labelled "Runs in" (All folders / Project folder / docs ...) under "Started". The two labels differ by one letter and both list the same folders. One more Tab goes to the side rail's Git button and then `<body>`: the view does not hold focus. "Run in" is drawn against the panel's left edge (x=304, the panel's own edge) while everything else is indented 12 px. Esc closes the view and returns focus to the box: good. Screenshot `key-8-run-in-two-selects.png`.
- **Why it matters for Oleh:** he reads labels to know which select he is in. "Run in" next to "Runs in" makes him stop and compare.
- **Suggested fix:** **Size:** small fix. Rename the filter to "Show" (Show: All folders), or drop it while only one folder runs anything. Give `.where` the panel's inline padding. Trap Tab in the view the way the dialogs do, or treat it as a region and send Tab past it back to the centre.

### KEY-9 polish: Quick Look: closing after paging returns focus to the first thumbnail; Space on a video closes instead of pausing

- **Area:** ui/src/viewers (`QuickLook.svelte`), ui/src/agents (`Transcript.svelte` `lookAt`)
- **Screen / size:** task page, Quick Look over the conversation, 1440x900.
- **Steps:** 1. A task whose step named `intro.webm` and `outro.webm` (real files). 2. Shift+Tab to "Play video intro.webm", Enter. 3. Right, Right, Left (paging), Space.
- **Expected:** focus returns to the thumbnail of the item last shown (as macOS Quick Look selects the item you paged to). On a video, Space or K pauses, or a line says how.
- **Actual:** paging is fast and right: each page moves focus to the new content, "2 of 3" updates, and Right on the last page stays there. On close, focus goes back to "Play video intro.webm", the one that opened it, not the one last shown. On an autoplaying video, Space closes Quick Look. Pausing takes Tab (to the `<video>`) and Space, and from then on Left/Right seek instead of paging, with nothing saying so. The Tab cycle still has one dead stop on `<body>` (still open: KEY-6 of 2026-12-07, in part).
- **Why it matters for Oleh:** after paging through screenshots he expects to land where he looked last, not three items back.
- **Suggested fix:** **Size:** small fix. Have `onclose` focus the thumbnail whose `seenKey` matches `peeking.list[peeking.at]` when it is in the DOM, falling back to `before`. For video, put "Space closes · Tab to the player" in the Close tooltip, or let K toggle play while the content has focus.

### KEY-10 minor: editing a Coordinator message started a task titled `<ovra-note>`

- **Area:** crates/core (task title fallback before naming, `orchestration/coordinator.rs` edit note), ui/src/list
- **Screen / size:** Coordinator page and task list, 1440x900.
- **Steps:** 1. Coordinator: "Which branch are we on?" (answered). 2. Edit it to "Which branch are we on? Please be brief.", Enter.
- **Expected:** the line says "· edited". Whatever the Coordinator does next is named in words.
- **Actual:** the fake Coordinator took the edit note as a new task (fake behaviour: text not ending in "?"). Ovra then showed that task as `<ovra-note>` in the list, in the conversation's task line, in the review dock and in a toast ("<ovra-note>: 3 changes to review"). The raw wrapper from `edit_note` is the title until naming runs, and naming failed ("could not name the task" in the daemon log). With a real Coordinator this needs both a task started from the note and a failed naming, so it is rare, but round 12 fixed the same kind of leak for `<untrusted>` (ADHD-3). Screenshot `key-2-edit-saved-focus-on-body.png` shows it.
- **Why it matters for Oleh:** a tag as a task name is noise, and it makes him distrust the list.
- **Suggested fix:** **Size:** small fix. Strip Ovra's own wrappers (`<ovra-note>`, `<edited>`, `<coordinator-message>`) when a title falls back to the prompt's first line. Fall back to the edited words, or to "Task" when nothing is left.

## What worked well

- Left/Right fold on the task row works at once. Up/Down/Home/End walk through task and agent rows. The menu key (Shift+F10) opens both row menus, and Esc returns focus to the row. "Open agents in the middle" is reachable with Down x3, Enter.
- The capsule shows itself on keyboard focus, not only on hover. Reply puts focus in the box with the quote above it.
- Edit: Enter opens a focused field, Enter saves, Shift+Enter breaks the line, Esc cancels. Only what happens after is wrong (KEY-3).
- Skip on a task's card moves focus to the next card, and "Skipped" shows as the answer.
- Quick Look: paging with the arrow keys, "1 of 2", the content refocused on each page, and Esc and Space both close. A video autoplays and its arrows are left to the player.
- Computer pane: number fields take arrows and Enter, the idle select works, and Esc closes Settings back to where he was.
- Servers: Ctrl+Alt+S focuses the view's heading, Run in is a native select, and Esc returns focus.
