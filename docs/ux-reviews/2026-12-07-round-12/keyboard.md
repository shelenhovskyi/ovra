# Keyboard power user (Oleh): round 12

Build: 27e13895, headless, Chromium (Playwright 1.63.0), 1440x900; one run at 1024x700.
Scope: side icon rail and parts list, layout switcher and full side, Quick look,
Copy / Copy as Markdown, "!" commands and Continue in Terminal, Coordinator
setup page, Needs you button with the list hidden. Fixtures: `small` (seeded),
scripted fake agent ("Split", "Tidy up" in my folder). 10 script runs, every
key press logged with the focused element, its box and whether a focus ring is drawn.

## Summary

Oleh can do every task in scope without the mouse, but the new layout parts
fail him in two hard ways: hiding the task list while the side is closed
(Mod+B, the new top-bar key) leaves an empty window, and arrowing along the side
rail drops him into a live shell that eats his next keys. Focus also drops to
`<body>` in seven places: the Coordinator setup page, the parts list and hiding
the conversation. The side rail can only be reached by Tab, as the last stop
after the side's own content (11 to 17 presses), and the palette has no
commands for most rail tabs. What is good: shortcuts match on `code` (they still
work on a Cyrillic layout), Quick look and Copy both return focus correctly,
and the rail menu works with Shift+F10.

### Keys per action (measured)

| Action                                    | Keys                                         |
| ----------------------------------------- | -------------------------------------------- |
| Page load to an open project              | 1 (Enter; the project button has focus)      |
| Task page (after Alt+J) to the side rail  | 17 Tab (11 with the side over the window)    |
| Task page to the parts list ("All parts") | 8 Tab + Enter, then focus is lost            |
| Last part in the parts list               | 8 Tab (no arrows, Home/End or typeahead)     |
| Coordinator box to Set up                 | Shift+Tab, Enter, 6 ArrowDown (wraps), Enter |
| Quick look "Open beside" after it opens   | 3 Tab (one stop is `<body>`)                 |
| Message Copy as Markdown                  | 13 Shift+Tab, Enter, ArrowDown, Enter        |
| "!" output to the Terminal                | 2 Shift+Tab, Enter                           |
| New agent: Name to Save                   | 10 Tab (Ctrl+Enter does nothing)             |

## Findings

### KEY-1 major: hiding the task list while the side is closed leaves an empty window; Esc out of the full side gets there too

- **Area:** ui/src/shell (ListShell.svelte, `.places.no-list` grid)
- **Window:** 1440x900 and 1024x700
- **Steps:** 1. Open the project; the Coordinator page shows with the side closed.
  2. Press Ctrl+B (or the top bar's "Show the task list" button).
  Second route (1024x700): 1. On a task with the side open, press Ctrl+Shift+C, then Ctrl+B
  (the side now covers the window). 2. Press Esc. 3. Press Esc again.
- **Expected:** the conversation takes the list's room (the code comment says so:
  "the centre takes its room"). Esc steps back to the layout from before the full side.
- **Actual:** the conversation's box is 0 px wide at x=8 (`main` box
  `{"x":8,"width":0,"height":844}`). The window is empty except for the rail, which
  moved to the left edge. The top bar still shows "conversation" as pressed.
  The focused message box is 0x360 px, so typing goes into a box nobody can see
  (`key1-ctrl-b-blank-1440.png`). On the Esc route, the first Esc leaves a 320 px side
  pinned to the left with the rail in the middle and empty space on the right.
  The second Esc gives the same empty window (`key1-esc-from-full-1024.png`).
  Cause: `.places.no-list` hides `.list` and `.handle` with `display: none`, and `.centre`
  has no `grid-column`, so auto-placement puts it in the first, 0 px column.
- **Why it matters for Oleh:** Mod+B is the first key a VS Code user tries for "more room".
  He gets an empty screen and has to guess that pressing it again fixes it. Esc, Esc
  ("close everything") from the full side gives the same broken screen.
- **Suggested fix:** give `.centre` `grid-column: 3` (or hide the list by width, not
  `display: none`), and add an e2e check: side closed, Ctrl+B, the message box is wider than 300 px.
  Esc from `full` should restore the list and conversation the person had before.
- **Size:** small fix

### KEY-2 major: arrowing along the side rail opens a shell and moves focus into it; the next keys go to bash

- **Area:** ui/src/side (Side.svelte `tabKey`), ui/src/terminal (focus on show)
- **Window:** 1440x900
- **Steps:** 1. On the "Split" task, Tab to the rail (17 presses). 2. Press ArrowDown to
  walk the tabs (Parts, Changes, Commands, Preview, Activity, Files, Git, Terminal).
  Or press ArrowUp on Parts, the first tab: it wraps to Terminal.
- **Expected:** arrows move along the rail. A tab whose panel takes typing (Terminal)
  opens only on Enter/Space, or at least leaves focus on the rail.
- **Actual:** every arrow switches the side's panel (automatic activation). When it reaches
  Terminal, a shell starts (`terminals.open` in the log) and focus jumps into
  "Terminal input". The following ArrowDown, Home and Tab presses go to bash: Tab
  printed "Display all 1627 possibilities?" (`key2-rail-arrows-into-shell.png`). Esc does
  not get out either (the shell takes it). Only Ctrl+` or Ctrl+Alt+B does, and nothing on
  screen says so. A single ArrowUp on the first tab is enough to land there.
- **Why it matters for Oleh:** he walks tablists with arrows by habit, and here that sends
  keys to a live shell in his project folder. Arrow, Tab and Enter typed into a shell can run things.
- **Suggested fix:** in `tabKey`, move focus only and open on Enter/Space (manual
  activation, as WAI-ARIA allows for panels that are slow or take focus). Or keep automatic
  activation but never let the Terminal panel take focus when it was opened by a rail arrow.
- **Size:** small fix

### KEY-3 major: the side's tabs have no keys and no palette commands, and the rail is the last Tab stop

- **Area:** ui/src/side (Side.svelte), ui/src/keys (board-commands.ts)
- **Window:** 1440x900, 1024x700
- **Steps:** 1. On a task, open the palette (Ctrl+Shift+P) and type "parts", "activity",
  "logs", "preview", "commands". 2. Without the palette, Tab from the task's Show changes to the rail.
- **Expected:** each side tab can be opened by name from the palette, with its key shown,
  as Files (Ctrl+Shift+E), Search (Ctrl+Shift+F), Git (Alt+Shift+G) and Terminal (Ctrl+`) already can.
- **Actual:** "parts" offers "Next part of this task that needs you" and "Expand or collapse
  the side". "logs" finds nothing, and neither do "activity" or "preview" as tabs. The rail comes
  after the side's whole content in Tab order: 17 Tabs from Show changes, 11 when the side covers
  the window. Settings > Keyboard has no row for the rail's arrows or Shift+F10.
- **Why it matters for Oleh:** "jump to the panel I want" is his core habit. Today it costs
  11 to 17 Tabs plus arrows, and the arrows are the trap in KEY-2.
- **Size:** flow change. A) One palette command per rail tab ("Side: Parts", "Side: Activity",
  "Side: Logs", ...), registered by Side.svelte from the visible tabs, with Mod+Alt+1..9 in rail
  order (the browser stand-ins already use Mod+Alt+digit). B) An F6 landmark cycle (top bar,
  list, conversation, side, rail) so every region is one key away. The rail would also move
  before the side's content in DOM order. Recommend A, plus moving the rail first in the side's
  Tab order.

### KEY-4 major: focus drops to `<body>` in seven places in the new screens

- **Area:** ui/src/coordinator/setup (SetupPage.svelte, TemplateSheet.svelte), ui/src/coordinator (Page.svelte, plan/memory), ui/src/side (Side.svelte `partList`/`partBack`), ui/src/shell (layout.svelte.ts)
- **Window:** 1440x900, 1024x700
- **Steps and results** (focus after each, from the key log):
  1. Coordinator ⋯ > "Set up the Coordinator…" > Enter: `<body>`.
  2. New agent sheet > Save: `<body>`.
  3. Esc from Set up back to the conversation: `<body>` (the message box is not focused).
  4. Palette > "Plan and memory": `<body>`, and Esc from it: `<body>`.
  5. Side > "All parts": `<body>` (`key4-parts-list-focus-lost.png`).
  6. Enter on a part row: `<body>`.
  7. Ctrl+Shift+C (hide the conversation) while focus was in it: `<body>`.
- **Expected:** focus goes to the new page's heading or first control (Set up: the Decides
  group; the part's chat: its message box; the list: its first row). Going back puts focus on
  the control that opened the page (More, the part row) or on the message box.
- **Actual:** after each step the next Tab starts from the top of the page (Project name),
  so 1 to 17 extra presses before he is back where he was.
- **Why it matters for Oleh:** after every open and close he has to find focus again, and
  there is no ring to show where he is.
- **Suggested fix:** focus the first control or the heading (with `tabindex="-1"`) when each
  view mounts, and give focus back on close as QuickLook.svelte already does (`before`/`back.focus()`).
- **Size:** small fix

### KEY-5 minor: the parts list is eight Tab stops with no arrows, and Esc in a part closes the whole side

- **Area:** ui/src/side (Side.svelte `partRow`, `partList`, Esc handling)
- **Window:** 1440x900
- **Steps:** 1. On the "Split" task, open Parts > All parts. 2. Tab into the list and press
  ArrowDown, End. 3. Enter on a part, then press Esc.
- **Expected:** the list acts as one stop with arrows, Home/End and typeahead, like the task
  list and the file tree do. Esc in a part's chat steps back to "All parts", one level.
- **Actual:** ArrowDown and End do nothing. Every row is its own Tab stop, so 8 Tabs reach
  the last part. Esc from a part's chat closes the side and puts focus on the header's
  "Changes 8, side panel" button, so getting back to the list takes 17 Tabs plus Enter plus
  "All parts". The rows also cut the part names at about 30 characters, and only the tooltip
  shows the rest.
- **Suggested fix:** one roving tabindex over `part-row` buttons (ArrowUp/Down, Home/End,
  first-letter typeahead). Esc in a part's chat sets `sidePick.part = null` and focuses that
  part's row; a second Esc closes the side.
- **Size:** small fix

### KEY-6 minor: Quick look puts its buttons after the file, Tab escapes the dialog, and Open beside leaves focus behind

- **Area:** ui/src/viewers (QuickLook.svelte)
- **Window:** 1440x900
- **Steps:** 1. On the "Tidy up" task, open the steps, then README.md, then Enter on "Open README.md".
  2. Press Tab four times. 3. Reopen, Tab to "Open beside", press Enter.
- **Expected:** "Open beside" is first in Tab order or has a key shown in its tooltip.
  Focus stays inside the modal. After Open beside, focus is on the file in the side.
- **Actual:** focus starts on the file body (no ring: `.content { outline: none }`). The
  Tab order is the code block's hidden Copy button, then `<body>` (focus leaves the modal
  dialog), then Open beside, then Close. Open beside moves the file into the side but
  focus goes back to "Open README.md" in the conversation, so reading the file in the side
  needs the rail route again (KEY-3). What works: Space and Esc both close, and focus returns to the link.
- **Suggested fix:** put the header before the content in Tab order (it already is in the DOM;
  focus the header's first button or give the content a visible focus ring). Keep focus inside
  with a focus wrap. Give Open beside a key (for example Mod+Enter, shown as "Open beside (Ctrl+Enter)"),
  and focus the opened file in the side afterwards.
- **Size:** small fix

### KEY-7 minor: the "How it runs" menu says it is a menu but ignores the arrow keys

- **Area:** ui/src/coordinator (Box.svelte "How should it run?" popover), ui/src/kit (Popover.svelte)
- **Window:** 1440x900
- **Steps:** 1. In the Coordinator box, Tab to "How it runs". 2. Enter. 3. Press ArrowDown, End, Home.
- **Expected:** arrows move between Coordinator, One agent, In my folder and Research only,
  as in every other Ovra menu (the More menu does, and wraps).
- **Actual:** focus stays on "Coordinator" for every arrow key. Only Tab moves (2 Tabs to
  "In my folder"). The items carry `role="menuitemradio"`, which promises arrows.
- **Suggested fix:** reuse the context menu's arrow handling (Up/Down/Home/End) in this popover.
- **Size:** small fix

### KEY-8 minor: the New agent sheet does not save with Ctrl+Enter, and Save is the 11th stop

- **Area:** ui/src/coordinator/setup (TemplateSheet.svelte)
- **Window:** 1440x900
- **Steps:** 1. Set up > Add agent… (Enter). 2. Type a name, Tab, type. 3. Press Ctrl+Enter.
- **Expected:** Ctrl+Enter saves, as it sends in every message box in Ovra. Or Enter in the
  Name field saves when the rest is optional.
- **Actual:** Ctrl+Enter does nothing. Save is 10 Tabs after Name, past two radios, four
  selects, a segmented group, a field and the instructions box. Also, the first Tab from Name
  goes to the "Kept for" radio, not "When to use". The grey placeholders ("builder", "Code
  changes with tests") look like filled-in values, so typed text went into the radio and was lost.
- **Suggested fix:** Mod+Enter submits the sheet. Make the placeholders read as examples
  ("for example: builder"), or drop them.
- **Size:** small fix

### KEY-9 minor: "Continue in Terminal" hands focus to the shell with no hint how to come back

- **Area:** ui/src/agents (the "!" run card), ui/src/terminal
- **Window:** 1440x900
- **Steps:** 1. In a task's box type `! git status`, Enter. 2. Shift+Tab twice to the
  icon-only "Continue in Terminal" (28 px). 3. Enter. 4. Press Esc.
- **Expected:** the tooltip names the way back, or Esc pressed twice quickly leaves the terminal.
- **Actual:** the command runs in the side's Terminal and focus goes into the shell. This
  part is good. Esc goes to the shell. Ctrl+` hides the terminal and puts focus back on
  "Continue in Terminal", which is the right place, but no tooltip, palette row or Settings
  line ties Ctrl+` to "leave the terminal". The card's three icon buttons (Copy, Run again,
  Continue in Terminal) have no keys of their own.
- **Suggested fix:** tooltip "Continue in Terminal (Ctrl+` to come back)". Name
  "Toggle terminal" in the palette as "Show, focus or hide the terminal".
- **Size:** small fix

### KEY-10 polish: Ctrl+Shift+C clashes with the browser's inspector in headless mode, and Settings > Keyboard misses the new keys

- **Area:** ui/src/keys (shortcut.ts `BROWSER_SAFE`, board-commands.ts), ui/src/settings (Keyboard pane)
- **Window:** 1440x900
- **Steps:** 1. Read the "Show the conversation" tooltip in the browser tab. 2. Open
  Settings, search "keyboard".
- **Expected:** in a browser tab, keys the browser keeps get stand-ins, as Mod+J, Mod+P and
  Mod+N already do. Settings > Keyboard lists every key the new screens answer to.
- **Actual:** "Show or hide the conversation" is Ctrl+Shift+C in the browser too, which is the
  DevTools inspector key in Chrome and Firefox. `BROWSER_SAFE` has no stand-in for it.
  Playwright cannot show whether the browser takes the key first, so this is from the code.
  Settings > Keyboard has no rows for Quick look (Space, Esc), the rail (arrows, Shift+F10 for
  "Choose side tabs") or Copy.
- **Suggested fix:** add `"Mod+Shift+C": "Alt+Shift+C"` (or similar) to `BROWSER_SAFE`. Add
  Quick look and rail rows to the Keyboard pane, under where they work.
- **Size:** small fix

Still open: MOT-6 (the hidden Copy and Reply buttons are a Tab stop for each message:
13 Shift+Tabs from the dock to the Copy of the last message).

## What worked well

- Shortcuts match on `KeyboardEvent.code`. With Cyrillic key values and Latin codes,
  Ctrl+B, Ctrl+Alt+B, Ctrl+Shift+C and Ctrl+Shift+P all worked.
- Focus after load is on the project button, so one Enter opens it, and focus then lands in the Coordinator box.
- Alt+J goes to the task that needs you and focuses "Show changes".
- The layout buttons' tooltips show the live key ("Show the side (Ctrl+Alt+B)"),
  and the palette lists all three layout commands with their keys.
- The rail's menu opens with Shift+F10 and with "Choose side tabs" from the palette. Arrows
  work in it, and Esc returns focus to the rail tab.
- Quick look: Space and Esc both close it and give focus back to the link that opened it.
- Copy: Enter on a message's Copy button opens Copy / Copy as Markdown. Arrow and Enter
  copy, the button says "Copied", and focus stays on it.
- The Coordinator setup page's Decides, Pace and Computer groups are single Tab stops with
  arrow keys. The whole page is 10 stops.
- Alt+N on a task opens a small "Tell the Coordinator" box that keeps focus inside and says "Esc closes this box".
- Ctrl+`out of the terminal returns focus to "Continue in Terminal", not to`<body>`.
