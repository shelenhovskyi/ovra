# Oleh, the keyboard power user: concept C "new window"

Build: d94586a plus the local ListShell CSS fix, headless, fake agent,
Chromium 158.0.8127.36, 1280x800 (also 1440x900 and 1100x700 dark).
Scope: start screen, list, Coordinator page and `Alt+N` quick box, task
centre and dock, permission answer, side and its tabs, review (Show changes,
Keep, Undo, Discard, Ask for changes), `Esc` order, `Mod+J`, `Mod+K`,
`Mod+,`. Fixtures: `small` (seeded). Stricter than the persona file: keyboard
only. No click or mouse after `page.goto`. `document.activeElement` was logged
after every key press (18 scripts, about 600 presses).

## Summary

Oleh can do the whole job without a mouse, but only with workarounds. Focus
falls to `<body>` after opening a project and after about ten other actions,
and three of the ways to "go to what waits" (`Mod+J`, the Needs you popover,
the toast's Show/Review) silently open nothing in the new window. The pieces
built for the keyboard work well: list arrows with roving tabindex and
`aria-current`, side tab arrows, the `Esc` order, the quick box and Settings.
The paths between the pieces do not: getting from the list to a task's dock
takes 12 to 14 Tabs. One shortcut is risky. `Ctrl+Shift+K` (VS Code's
"delete line") keeps the task's changes even while he is typing in the quick
box over it.

Keystroke count for "load, give a task, keep the first part" with today's
keys: 18 presses besides the typed text (Enter, Alt+N, Enter, Shift+Tab x6,
Down x2, Enter, Tab x4, Enter, Ctrl+Shift+K). If `Mod+J` worked as specified
(open the part, focus the thing that waits), it would be about 5.

## Findings

### KEY-1 major: after a project opens, focus is on `<body>` and typing goes nowhere

- **Area:** ui/src/coordinator (Page), ui/src/shell (ListShell)
- **Steps:** 1. Load the app. Focus is on the Recent project (good). 2. Press
  Enter. 3. Type "Write release notes".
  Also: reload with the project remembered.
- **Expected:** The app opens on the Coordinator (spec 1), so focus goes to
  its box ("What should be done?") and he can type at once.
- **Actual:** `activeElement` = BODY after Enter, and BODY again after a
  reload. The typed text is lost (`#coordinator-dock` value `""`). The box is
  11 Tabs away (project, Needs you, Search, New tasks, Settings, Coordinator
  row, Earlier tasks, Settings, New tasks again, box). The only quick way in
  is `Alt+N`, and only the row's hint suggests it.
  (keyboard-project-open-focus-on-body-1280-light.png)
- **Why it matters for Oleh:** this is the first action of every session,
  and it already needs a trick.
- **Suggested fix:** when a project opens (start screen, switcher, restore),
  focus `#coordinator-dock`, the same thing `Alt+N` does on that page. Do not
  steal focus when the page is shown again from the list row. (small)

### KEY-2 major: `Mod+J`, the Needs you popover and the toast's Show/Review do not open the task

- **Area:** ui/src/needs (`walk.svelte.ts`), ui/src/notify (`Notifications.svelte`)
- **Steps:** 1. Start "Sandboxed run the tests" (it asks permission) or
  "Write release notes" (parts become Ready for review).
  2a. Press `Alt+J` (the browser stand-in for `Mod+J`; `Ctrl+J` does nothing
  in a tab, as designed). 2b. Tab to "Needs you · 1", press Enter, then Enter
  on the entry. 2c. Tab to the toast's "Show" or "Review" and press Enter.
- **Expected:** the task (or part) opens in the centre, on the changes for a
  review, with focus on the thing that waits (approval box or Show changes),
  as ADR 0022 / `walk.svelte.ts` describe.
- **Actual:** 2a: focus moves to the list row (`data-need-lead`), but
  `aria-current` stays on the Coordinator and the centre does not change.
  2b: the popover closes and nothing opens; focus goes back to the Needs you
  button. 2c: the toast closes and nothing opens; focus goes to BODY. All
  three call `workspace.openSheet(...)`, which the new window ignores; it reads
  `workspace.selected` / `openTask`.
  (keyboard-altj-focuses-row-but-task-not-opened-1280-light.png)
- **Why it matters for Oleh:** `Mod+J` is his main loop key ("next thing").
  Today it is a "focus a row" key, and the popover and toast are controls that
  do nothing. Workaround: press Enter on the row `Alt+J` focused, then Tab into
  the task.
- **Suggested fix:** in the new window, make `openNeed` call
  `workspace.openTask(need.session)`, plus `setSide({ open: true, tab:
  "changes" })` for reviews. Then focus `[data-need]` / the dock's primary
  control after `tick()`. Do the same in Notifications' `board` branch. Add
  an e2e test: Alt+J opens the waiting part.

### KEY-3 major: `Ctrl+Shift+K` keeps changes while focus is in a text field over the task

- **Area:** ui/src/review (`DecisionBar.svelte` registers `review.keep` globally), ui/src/keys
- **Steps:** 1. Open a part, press Enter on "Changes 1" (side opens).
  2. Press `Alt+N`, type "Keep in mind: ". 3. Press `Ctrl+Shift+K`.
- **Expected:** a shortcut that changes his project does nothing while he is
  typing in another box (the quick box says "You stay where you are"). At most
  it acts when focus is in that task's centre or side.
- **Actual:** the part underneath becomes "Kept" (list row "docs Kept"). The
  Undo in the header is hidden under the quick box.
  (keyboard-ctrl-shift-k-in-quick-box-keeps-task-below-1280-light.png)
- **Why it matters for Oleh:** `Ctrl+Shift+K` is "delete line" in VS Code,
  and his fingers press it while editing text. Undo exists, so nothing is lost
  for good. But a key that lands his project changes while he is typing
  elsewhere breaks his trust in every shortcut.
- **Suggested fix:** ignore `review.keep` when the event target is editable
  (textarea, input, contenteditable) or inside a popover or dialog. Or limit
  it to focus inside the selected task's centre or side. (small)

### KEY-4 major: focus is lost to `<body>` after many actions

- **Area:** ui/src/centre, ui/src/review, ui/src/side, ui/src/coordinator
- **Steps / Actual** (each measured with `document.activeElement` right after the key):

  | Action (keyboard)                                             | Focus lands on                        |
  | ------------------------------------------------------------- | ------------------------------------- |
  | Enter on the project (start screen)                           | BODY (KEY-1)                          |
  | Enter on "Show changes" in the dock                           | BODY (the button is replaced by Keep) |
  | Enter on "Undo" after Keep                                    | BODY                                  |
  | Enter on "Look" in "These wait for you" (Coordinator page)    | BODY (task opens)                     |
  | Enter on "Part of …" / "From your message" in the task header | BODY                                  |
  | Esc that closes the side (focus was in the side)              | BODY                                  |
  | Esc in the "Ask for changes" field                            | BODY (draft is kept, good)            |
  | Enter on the toast's Show/Review                              | BODY                                  |
  | Tab out of the palette with a short list                      | BODY (KEY-8)                          |

- **Expected:** each action leaves focus on a defined target. After Show
  changes: Keep, or the first file. After Undo: the decision bar's primary
  button. After opening a task from a link: its dock. After closing the side:
  the "Changes N" button. After Esc in Ask for changes: the Ask for changes
  button.
- **Why it matters for Oleh:** from BODY his next Tab starts at the browser's
  address bar, then the top bar. Each lost focus costs 5 to 12 presses to get
  back.
- **Suggested fix:** one small change per owner. The decision bar focuses Keep
  after `onshow`, and its primary button after Undo. Side's close and `Esc`
  focus the centre's `centre-side` button. Centre focuses the dock when a task
  opens from a link or button (not from list arrows). Each with a unit test on
  `document.activeElement`.

### KEY-5 major: no key moves from the list into the open task; the dock is 12 to 14 Tabs away

- **Area:** ui/src/shell (ListShell), ui/src/list, ui/src/centre
- **Steps:** 1. Arrow to a part in the list, press Enter (it opens; focus
  stays on the row, which is fine for scanning). 2. Try to reach the task's
  dock.
- **Expected:** one key to go from the list to the centre and back, such as
  F6 / Shift+F6 between landmarks (list `nav`, centre `main`, side `aside`),
  `ArrowRight`, or Enter moving focus to the dock while Space only previews.
- **Actual:** F6 and ArrowRight do nothing. Tab walks the list foot, then
  every header control, then the transcript (`role=log tabindex=0`), then each
  `<summary>`. Measured: 12 Tabs to "Show changes" (part), 14 to the reply box
  (parent), 13 to the approval buttons. Getting back to the list from the
  Coordinator dock takes 6 Shift+Tabs. The transcript grows, and the count
  grows with it.
- **Why it matters for Oleh:** "list on the left, one task in the centre" is
  the whole layout. Moving between the two is his most frequent move, and it
  is the slowest.
- **Suggested fix:** add F6 / Shift+F6 landmark cycling in ListShell (list,
  centre dock, side tabs). Show it in the palette and in Settings > Keyboard.
  Optionally let `ArrowRight` on a list row focus the centre's dock. The
  `Tab` stop on the selected row already exists and makes the way back cheap.

### KEY-6 major: in the approval dock, Tab reaches "Always allow exactly this command" before Deny and Allow once

- **Area:** ui/src/approvals (`ApprovalBox.svelte`, shown in the centre's dock)
- **Steps:** 1. Open "Sandboxed run the tests" from the list. 2. Tab into the
  dock.
- **Expected:** Tab order Deny, then Allow once (the one with `Ctrl+Enter`).
  The broad rule ("always … in this project") comes last or sits behind a
  menu.
- **Actual:** the order is Change access…, Deny and explain…, the command
  `<pre>`, **Always allow exactly this command in this project**, Deny,
  Allow once. My own Tab-until-"allow"-then-Enter script hit "Always allow"
  and saved a project rule. `Ctrl+Enter` works only while focus is inside the
  box, and nothing puts it there: opening the task from the list or "Look"
  leaves focus on the row or on BODY. Pressing `Ctrl+Enter` then does nothing,
  with no hint why.
  (keyboard-toast-covers-approval-buttons-1280-light.png: the toast also
  covers "Always allow" and Deny)
- **Why it matters for Oleh:** fast Tab-Enter is how he answers. The first
  "allow" his Tab finds is the widest answer, a quiet security loosening.
- **Suggested fix:** put "Always allow …" after Allow once in the DOM, or in a
  "More answers" menu. When a task opens on a waiting approval, focus the box
  (`data-need`), so `Ctrl+Enter` and `Ctrl+Backspace` work at once. (small for
  the order; the focus part comes with KEY-2)

### KEY-7 minor: toasts cover the dock and the controls that have focus, and only the end of the Tab order reaches them

- **Area:** ui/src/notify, ui/src/shell
- **Steps:** 1. Start any task, open a part or the permission task at
  1280x800. 2. Tab through the dock.
- **Expected:** a notification never covers the control that has focus
  (WCAG 2.4.11); Esc or a key dismisses it.
- **Actual:** the toast sits over Discard / Ask for changes and over Always
  allow / Deny, and tabbed focus disappears under it. On the Coordinator page
  it covers the header (confirms the starter's note). It is reached only after
  the dock (Tab 8 and 9 from the box). Esc in the dock does not dismiss it. A
  new "N changes to review" toast came back after each Keep or Undo.
- **Why it matters for Oleh:** he cannot see where focus is, and he cannot
  get rid of the toast without Tabbing to its X.
- **Suggested fix:** place toasts above the dock (or top right of the
  centre, clear of the header). Dismiss the newest with Esc, after the
  innermost-close chain has nothing left to close.

### KEY-8 minor: Tab in the palette either gets stuck (Esc stops working) or closes it and drops focus

- **Area:** ui/src/palette
- **Steps:** 1. `Ctrl+K`, type `>` (long list), press Tab, press Esc.
  2. `Ctrl+K` with an empty query or "read" (short list), press Tab.
- **Expected:** Tab stays in the palette (or moves the selection). Esc closes
  it from anywhere inside it.
- **Actual:** 1. Focus moves to `ul#palette-list` (a scroll container). Esc
  does nothing and the palette stays open until Shift+Tab, then Esc. 2. The
  palette closes and focus goes to BODY.
- **Why it matters for Oleh:** Tab is a reflex in a list. A palette that
  traps Esc, or vanishes and loses focus, is jarring.
- **Suggested fix:** handle Esc on the palette's dialog element, not only on
  the input. Make Tab a no-op (or ArrowDown) in the input, and set
  `tabindex="-1"` on the listbox. (small)

### KEY-9 minor: "Earlier tasks" in the list foot does nothing, and the palette has no way to reach it either

- **Area:** ui/src/shell (ListShell does not register `agents.history`), ui/src/list
- **Steps:** 1. Tab to "Earlier tasks" in the list foot, press Enter.
  2. `Ctrl+K`, type "earlier tasks".
- **Expected:** Earlier tasks open in the centre (spec section 3), or the row
  is not shown until they do.
- **Actual:** nothing happens and focus stays on the row. `agents.history` is
  registered only by the classic Shell and the board, so `run()` finds no
  command. The palette says "No matching files or commands". The centre view
  is still to be built, but today the row is a dead control and keyboard users
  find it on every Tab pass.
- **Suggested fix:** register `agents.history` in ListShell (or hide the row)
  until the centre view lands. (small)

### KEY-10 minor: the palette has none of the new window's places

- **Area:** ui/src/palette, ui/src/keys, ui/src/list
- **Steps:** `Ctrl+K`, type "coord", "release" (a task title), "side",
  "keep".
- **Expected:** "Go to Coordinator", the tasks by title, "Show or hide the
  side" and "Keep changes", each with its shortcut.
- **Actual:** "coord" finds a long file path first, then "Tell the
  Coordinator Alt+N". There is no command to go to the Coordinator page.
  "release" finds no task. "Show or hide the side" has no key. "keep" finds
  "Editor Keep tab" and "Settings General", but not Keep changes.
- **Why it matters for Oleh:** the palette is where he discovers keys and
  jumps. The window's main places are not in it.
- **Suggested fix:** register `list.coordinator` ("Go to the Coordinator",
  with a key such as `Mod+0` and its browser stand-in) and the open project's
  tasks as palette items. Give `side.toggle` a key (`Mod+\` is the editor's;
  `Mod+Alt+B`?). Show `review.keep` while a task is open.

### KEY-11 minor: Discard's confirm takes no focus and ignores Esc

- **Area:** ui/src/review (`DecisionBar.svelte`)
- **Steps:** 1. Open a part, Tab to Discard, press Enter. 2. Press Esc.
- **Expected:** focus moves to the confirm ("Cancel" or "Discard for good"),
  Esc cancels and returns focus to Discard.
- **Actual:** focus stays on Discard, which is now `aria-disabled`. Tab
  reaches "Discard for good" (drawn top right) before "Cancel" (drawn below
  left), so the Tab order does not match the visual order. Esc does nothing
  and the confirm stays. (keyboard-discard-confirm-esc-ignored-1280-light.png)
- **Suggested fix:** focus Cancel when the confirm appears, make Esc cancel,
  and match the DOM order to the visual order. (small)

### KEY-12 minor: opening the side leaves focus on a button that jumps across the screen; the side's tabs are 9 Tabs later

- **Area:** ui/src/side, ui/src/centre
- **Steps:** 1. Open a part, Tab to "Changes 1", press Enter.
- **Expected:** focus goes to the selected side tab (or the first file), or
  stays on a toggle that keeps its place.
- **Actual:** focus stays on the toggle, which moves from x=1121 to x=689 and
  changes its accessible name to "Hide the side". The side's tablist comes
  after the whole centre (header, transcript, dock): 9 more Tabs. Once there,
  Left/Right/Home/End work and wrap.
- **Suggested fix:** when the side opens from the keyboard, focus its
  selected tab. `Esc` brings focus back to the toggle (see KEY-4). (small)

### KEY-13 minor: Keep before the changes were shown is silent, and Undo has no key

- **Area:** ui/src/review
- **Steps:** 1. Open a part (changes not shown), press `Ctrl+Shift+K`.
  2. Show changes, press `Ctrl+Shift+K`, press `Ctrl+Z`.
- **Expected:** step 1 opens the changes, or says "Look at the changes
  first". Undo has a key, shown next to "Kept".
- **Actual:** step 1 does nothing (no live-region text, no focus change).
  After Keep, focus lands on the status line "Kept. Undo is beside "Kept" at
  the top." (good). `Ctrl+Z` does nothing, and Undo is 5 Shift+Tabs back.
- **Suggested fix:** in `keep()`, when `!shown`, announce and call
  `showChanges()`. Give Undo a key while the decided task is open (for
  example `Mod+Shift+Z`, or `Mod+Z` when focus is not in a text field) and
  show it on the button. (small)

### KEY-14 minor: list arrows misbehave at the edges; no type-ahead

- **Area:** ui/src/list (`List.svelte` `onkeydown`)
- **Steps:** 1. Tab to "Earlier tasks" in the foot. 2. Press ArrowDown.
  3. In the rows, type "d".
- **Expected:** ArrowDown from the foot moves to Settings, or does nothing.
  Typing a letter jumps to the next row that starts with it, as in a tree.
- **Actual:** ArrowDown from the foot jumps to the Coordinator row at the top
  (index -1 becomes 0). Type-ahead does nothing. Down past the last row and Up
  past the first stop correctly.
- **Suggested fix:** return early when `document.activeElement` is not a
  `[data-row]`. Add first-letter type-ahead over row titles. (small)

### KEY-15 minor: shortcuts are not shown where the controls are

- **Area:** ui/src/shell (TopBar, NeedsButton), ui/src/list, ui/src/review, ui/src/approvals
- **Actual:** the Next key (`Alt+J` in a tab, `Ctrl+J` in the app) appears
  only in the palette, not on the "Needs you" button. Deny's
  `Ctrl+Backspace` is only in a `title`. Undo has no key. Of the controls in
  scope, only the top bar search has `aria-keyshortcuts`; the Coordinator row
  (Alt+N), the Settings row (Ctrl+,), Keep (Ctrl+Shift+K) and Allow once lack
  it. The visible `<kbd>` hints are there and correct for the browser (Alt+N,
  Ctrl+,, Ctrl+Shift+K, Ctrl+Enter).
- **Suggested fix:** add the Next key to the Needs you button (`title` plus
  `aria-keyshortcuts`), and `aria-keyshortcuts` wherever a `<kbd>` is drawn.
  (small)

### KEY-16 polish: duplicate and long Tab stops before the content

- **Area:** ui/src/shell (TopBar), ui/src/coordinator (Page header)
- **Actual:** "New tasks: Edit files" is a Tab stop in the top bar and again
  in the Coordinator header (confirms the starter's note). Five top-bar stops
  come before the list on every wrap-around.
- **Suggested fix:** show the chip in one place only (the Coordinator header
  on that page). Consider a "Skip to task" link as the first stop.

### KEY-17 polish: the side's tab list wraps at 1280 and 1100

- **Area:** ui/src/side
- **Actual:** at 1280x800, "Activity" wraps to a second line of the tab
  capsule, so ArrowRight from Preview moves focus down and to the far left. At
  1100x700 the side shows three rows of controls before its content, and the
  summary breaks mid-word ("comman / d ran").
  (keyboard-keep-focused-1100-dark.png)
- **Suggested fix:** keep the tab list on one line (smaller padding, or let
  Task's copy / Your project share the row with Side/Half/Full only when
  wide).

### KEY-18 polish: the starter's count and time notes, confirmed

- **Area:** ui/src/shell (NeedsButton), ui/src/list, ui/src/centre
- **Actual:** the top bar shows "Needs you · 3" while the list group shows
  "Needs you · 1": parts versus tasks. After a quick-box task it was 6 versus
  2. The list says "waiting 1 min" two seconds after the start, while the
  task header says "waiting under 1 min" at the same moment.
- **Suggested fix:** count the same thing in both places (tasks, or
  "3 things in 1 task"), and use one time formatter for the row and the
  header. (small)

## What worked well

- The start screen puts focus on the Recent project; Enter opens it in 58 ms.
- List: Up/Down/Home/End with a roving tabindex. Enter sets `aria-current`,
  and Tab back into the list lands on the selected row. Rows do not move
  while focus is in the list.
- The `Esc` order is exactly as specified: quick box, then Half to Side, then
  side closed. Then nothing, with no surprise navigation.
- The `Alt+N` quick box: focus goes in, Enter starts, the note confirms it
  ("Started … Esc closes this box"), and Esc keeps the draft ("Draft kept" on
  the row, restored on the next `Alt+N`). Focus returns to where it was. On
  the Coordinator page `Alt+N` focuses the page's own box.
- `Ctrl+,` opens Settings with focus in its search field. Esc closes it and
  returns focus to the exact control he left.
- The side's tablist is a real tablist: arrows with wrap, Home/End, and the
  tab is shown as it is focused.
- Keys match on `KeyboardEvent.code`: synthetic `Alt+N` with `key: "(Cyrillic te)",
  code: "KeyN"` and `Ctrl+K` with `key: "(Cyrillic el)", code: "KeyK"` both worked.
  Browser-safe stand-ins (Alt+N, Alt+J) are what the UI and palette show.
- Focus rings are visible everywhere tested: a 2px outline, about 6:1
  (light) and 8.5:1 (dark, rgb(95,191,220) on rgb(21,24,29)) against the
  island. The Coordinator box shows focus with its border.
- The project switcher menu: Enter opens it, arrows move, Esc returns to the
  button.

## Screenshots

In `/tmp/claude-0/ux/keyboard/keep/`:

- `keyboard-project-open-focus-on-body-1280-light.png` (KEY-1)
- `keyboard-altj-focuses-row-but-task-not-opened-1280-light.png` (KEY-2)
- `keyboard-ctrl-shift-k-in-quick-box-keeps-task-below-1280-light.png` (KEY-3)
- `keyboard-toast-covers-approval-buttons-1280-light.png` (KEY-6, KEY-7)
- `keyboard-discard-confirm-esc-ignored-1280-light.png` (KEY-11)
- `keyboard-keep-focused-1100-dark.png` (KEY-17, focus ring in dark)
