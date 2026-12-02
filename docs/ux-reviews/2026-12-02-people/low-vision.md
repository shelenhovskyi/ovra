# Halyna (low vision, 200% zoom): people round

Build: `main` 319269d, headless, Playwright Chromium, fake agent. Main
viewport 640x400 CSS px at deviceScaleFactor 2 (a 1280x800 window at 200%),
dark and light; checks also at 1280x800 at 100%, and with
`prefers-contrast: more`.
Scope: first screen, giving a task, answering a request, following progress,
reviewing a split task (Show changes, Keep, Undo, Discard, Ask for changes),
the side (Side and Full), Settings, the palette, coming back after a reload.
Fixtures: `small` (seeded).

Method: eight scripted walks (scratch folder, not in the repository). They
logged the boxes of the list, centre, dock and side; the contrast of every
visible text node against its real background; the contrast of every icon;
controls that are clipped or outside the viewport; whether a click point
really hits a control (`elementFromPoint`); the focus ring of each Tab stop;
and where toasts sit relative to the focus.

## Summary

At 200% Halyna can give a task, answer a request and keep a part. Each step
needs something she cannot see without hunting: the answer buttons are below
the fold, the first choices of "How it runs" are hidden, and a toast covers
the rows she has to open next. Reviewing is the worst step. Show changes
leaves about one line (32 CSS px) for the changes, because the decision bar
stacks three full-width rows under it. The window cannot be made larger from
inside Ovra either: Ctrl+= is used for "Zoom in file text", and every font is
set in px. Contrast is good everywhere I measured (lowest active text 4.71:1
in light, 5.37:1 in dark; icons at least 3.17:1), and the focus rings are
clear.

## Findings

### LV-1 major: At 200%, Show changes leaves one line for the changes

- **Area:** ui/src/side, ui/src/review (`DecisionBar.svelte`)
- **Steps:** 1. At 640x400, start "Write the notes" with the Coordinator.
  2. Open the part "docs" in the list. 3. Press Show changes. 4. Click
  NOTES.md.
- **Expected:** Most of the side shows the changes. Keep, Discard and Ask for
  changes stay reachable in one compact row.
- **Actual:** The side takes the centre's place (good). Its tabs and
  "Task / Project" switch take about 140 px, and the decision bar takes
  about 190 px: a cut sentence, then Discard, Ask for changes and Keep, each
  on its own row. The changes get the strip between them, 32 CSS px: one
  line ("Wrote NOTES.md."), and the file's diff is not in sight
  (`lv1-diff-one-line-200pct.png`). "Expand the side" (Full) gives about
  130 px, still less than a third of the height. Its header puts "Back to
  the task", the tabs and the task title in one row.
- **Why it matters for Halyna:** She reviews one line at a time and
  scrolls in a 32 px slot. She cannot tell what the agent changed before she
  presses Keep, and Keep is the biggest thing on the screen.
- **Suggested fix:** Below about 760 px CSS width:
  - (a) Put the decision bar in one row: Keep, and an "Other choices" menu
    for Ask for changes and Discard. Hide the explanatory sentence (it can
    be a tooltip).
  - (b) Show changes opens Full, the tab row and the Task/Project switch
    share one line, and the summary ("What was done", "Checked") folds once
    a file is opened.
- **Size:** flow change

### LV-2 major: Toasts cover the task list at 200% and come back after every Keep

- **Area:** ui/src/notify (`Notifications.svelte`, `notifier.svelte.ts`)
- **Steps:** 1. At 640x400, start "Write the notes"; wait for the three
  parts. 2. Open "docs", Show changes, close the side, Keep. 3. Try to open
  "tests" in the list.
- **Expected:** A toast does not hide what she needs next. While the page
  already lists the same thing ("These wait for you", the list row), there is
  no toast.
- **Actual:**
  - Toasts lie over the list column, which is 256 px wide at this size.
  - "Write the notes: 3 changes to review" is 104 px tall. Together with
    "Fix the typo in the readme is done." they cover the whole list below
    "Needs you", while "These wait for you" on the Coordinator page says the
    same thing (`07-coordinator-with-parts`).
  - After Keep, a new "Write the notes: 2 changes to review · Review" toast
    appears over the rows "tests" and "lint"
    (`lv2-toast-covers-next-parts-200pct.png`). A click on "tests" landed on
    the toast and timed out. The attention toast stays until she closes it.
  - At 1280x800 the same flow showed no toast.
- **Why it matters for Halyna:** She keeps the next part by clicking the
  next row. At 200% that row is under a toast, and the toast is far from the
  decision bar she is looking at.
- **Suggested fix:** Give the "N changes to review" and "is done" toasts the
  same rule the task toasts already use: no toast while the list or "These
  wait for you" is in sight. A count that goes down updates silently and
  never raises a new toast. Below about 760 px, place toasts at the top edge
  of the centre and make them one line high.
- **Size:** small fix

### LV-3 major: A request's answers are below the fold at 200%, with no sign there is more

- **Area:** ui/src/approvals (security-sensitive: reviewer needed),
  ui/src/centre (`Centre.svelte` dock)
- **Steps:** 1. At 640x400, choose How it runs > In my folder, give "Fix
  the typo in the readme". 2. Open the task when it asks to change
  README.md.
- **Expected:** Deny and Allow once are in sight as soon as the request is.
- **Actual:**
  - The dock is 210 px tall and its content is 338 px. Deny, Allow once and
    "Always allow README.md in this…" are 34 px below the window's edge,
    with no scroll cue (`lv4-approval-answers-below-fold-200pct.png`).
  - What she sees is "Deny and explain…" and the diff.
  - After scrolling, "Always allow" is cut to "Always al…". The task's
    title is cut to "Fix the t…".
  - The conversation gets 0 px while the request is open.
- **Why it matters for Halyna:** She sees a question and no answer button.
  She has to guess that the inside of the dock scrolls. The only answer in
  sight, "Deny and explain…", is the one she least wants.
- **Suggested fix:** Pin the answer row (Deny, Allow once, and Always allow
  under it) to the bottom of the card, and let the diff scroll above it.
  Let "Always allow …" wrap instead of cutting it. Move "Deny and explain…"
  next to Deny.
- **Size:** small fix

### LV-4 major: "How it runs" hides its first two choices at 200%

- **Area:** ui/src/coordinator (the How it runs menu)
- **Steps:** 1. At 640x400, open the project. 2. Click "How it runs:
  Coordinator" in the box.
- **Expected:** All four choices are in sight and can be clicked.
- **Actual:** The menu opens upward and is cut by the centre: only "In my
  folder" and "Research only" can be seen and clicked. "Coordinator" (y=139)
  and "One agent" (y=183) are under the header: `elementFromPoint` does not
  reach them. Home moves the focus to "Coordinator", but it stays hidden
  (`lv3-how-it-runs-menu-clipped-200pct.png`).
- **Why it matters for Halyna:** She cannot pick "One agent". After
  choosing "In my folder" once, she cannot see the item that takes her back
  to the Coordinator.
- **Suggested fix:** Render the menu in the top layer (popover or fixed
  position, as the access menu does since SEC-1), keep it inside the window
  and let it scroll when there is no room.
- **Size:** small fix

### LV-5 major: The window cannot be zoomed from inside Ovra; Ctrl+= goes to file text

- **Area:** app (`tauri.conf.json`), ui/src/editor (`commands.ts`),
  ui/src/shell (`theme.css`)
- **Steps:** 1. Open a task at 1280x800. 2. Press Ctrl+= twice. 3. Set
  the root font size to 32 px (a larger default font).
- **Expected:** Ctrl+= / Ctrl+- / Ctrl+0 make the whole window larger or
  smaller and remember it, as in every browser and in VS Code, or Settings
  has a text size.
- **Actual:**
  - Ctrl+= runs "Zoom in file text" and calls `preventDefault`, so in
    headless mode the browser's own zoom key is swallowed. The task's text
    stays at 15 px, and the review diff does not use that setting.
  - All type tokens are px (`--t-body: 15px`), so a larger default font
    changes nothing (16 px stayed 16 px).
  - The desktop window does not turn on webview zoom, and View has no
    Zoom In / Zoom Out.
  - Settings > General > Look only says "Follows your system".
- **Why it matters for Halyna:** Her only route to 200% is scaling the
  whole OS. She cannot enlarge Ovra alone, and in a browser the key she has
  used for twenty years does nothing.
- **Suggested fix:** Two options:
  - (a) Mod+= / Mod+- / Mod+0 zoom the whole window: Tauri
    `zoomHotkeysEnabled` or `set_zoom`, persisted, plus View > Zoom In /
    Zoom Out / Actual Size. Keep the file-text zoom in Settings > Editor
    and in the palette.
  - (b) A "Text size" field in Settings > General that scales the type
    tokens (rem based).
    In both cases, leave Ctrl+= to the browser in headless mode.
- **Size:** flow change

### LV-6 major: At 200% the list keeps 40% of the width; titles are cut and the conversation is gone

- **Area:** ui/src/shell (`ListShell.svelte`), ui/src/centre,
  ui/src/coordinator. Still open (concept-c #4, A11Y-4), in part: the side
  now takes the centre's place instead of squeezing it.
- **Steps:** 1. At 640x400, open the project, then a task.
- **Expected:** The centre gets most of the width; the list can be folded.
  The page and task titles can be read.
- **Actual:**
  - The list stays 256 of 640 px.
  - The Coordinator page's heading `h2 "Coordinator"` is 6 px wide (needs
    92 px): only a "(" remains (`lv8-coordinator-row-ring-and-clipped-title-200pct.png`).
  - Task titles are cut to 9 to 18 characters ("Fix the t…", "Write the
    docs n…") with no way to read them in place.
  - The task header wraps to three rows (about 122 of 344 px).
  - With a request or the decision bar open, the conversation gets 0 to
    96 px.
- **Why it matters for Halyna:** She does not see the agent's words, and
  the only place that names the task is the list row.
- **Suggested fix:** Below about 760 px:
  - (a) The list becomes a drawer opened from the top bar (Alt+1), and the
    centre takes the full width.
  - (b) Keep the list but narrow it to icons and status dots, with names in
    tooltips.
    In both cases, the title gets its own line before the header's buttons.
- **Size:** flow change

### LV-7 minor: After a reload she lands on the Coordinator page, not on the task she had open

- **Area:** ui/src/shell (`last-project.ts`), ui/src/list
- **Steps:** 1. Open the part "lint". 2. Reload (or come back after the
  app restarts).
- **Expected:** The same task is open, with the same side state.
- **Actual:** The Coordinator page opens, and the parts are folded again
  into "3 parts ready", so "lint" is not even in the list until she unfolds
  it (`lv6-after-reload-lost-place-200pct.png`).
- **Why it matters for Halyna:** Finding her place again at 200% costs
  several scans of a list that only partly fits on screen.
- **Suggested fix:** Remember the open task (and whether the side was open)
  per project, next to the last project, and unfold its parent.
- **Size:** small fix

### LV-8 minor: The open Coordinator row looks focused while the focus is in the box

- **Area:** ui/src/list (`List.svelte`, `.coordinator[aria-current="page"]`)
- **Steps:** 1. Open the project: focus goes to the Coordinator box.
  2. Look at the screen, then Tab to the list splitter.
- **Expected:** Only the focused control has the accent ring. The open row
  is marked like an open task row (bar and fill).
- **Actual:** The open Coordinator row has an inset 1 px accent ring, and
  the focused box has an accent ring of the same colour. Two rings are on
  screen at once (`lv8-coordinator-row-ring-and-clipped-title-200pct.png`,
  `61-splitter-focus`). Open task rows use a bar and a fill instead.
- **Why it matters for Halyna:** She finds the focus by its ring. With two
  rings she types into the wrong place or presses Enter on the row.
- **Suggested fix:** Use the task rows' marking (left bar and `--sel`
  fill) for the open Coordinator row, and keep the ring for the focus only.
- **Size:** small fix

### LV-9 minor: The focus ring on filled accent buttons barely differs from the button

- **Area:** ui/src/shell (`theme.css` `:focus-visible`), ui/src/review
- **Steps:** 1. Tab to Show changes or Keep changes (filled accent) in
  dark.
- **Expected:** A clearly different mark on focus.
- **Actual:** The ring is 2 px of the same accent `rgb(95,191,220)` with a
  1 px offset, so the focused button looks like the same pill with a
  slightly thicker edge (`71-show-changes-focus`). On every other control
  the ring is clear.
- **Why it matters for Halyna:** Keep is the button she most needs to
  know is focused before pressing Enter.
- **Suggested fix:** On filled buttons use a 2 px offset with a ring in
  `--text`, or a two-tone ring (dark inner, accent outer).
- **Size:** small fix

### LV-10 minor: The decision bar cuts its own sentence at 200%

- **Area:** ui/src/review (`DecisionBar.svelte`)
- **Steps:** 1. At 640x400, open a part waiting for review.
- **Expected:** The sentence wraps, or is not shown.
- **Actual:** "Keep adds these changes to your project. …" ends in an
  ellipsis. The rest ("Nothing is uploaded.") is visible only in Full.
- **Why it matters for Halyna:** The cut part is the reassurance she
  reads before Keep.
- **Suggested fix:** Let it wrap. If there is no room, drop the line (see
  LV-1a) instead of cutting it.
- **Size:** small fix

### LV-11 polish: The first screen opens scrolled, with its heading and Settings off-screen

- **Area:** ui/src/start, ui/src/shell (`TopBar.svelte`)
- **Steps:** 1. At 640x400, load the app with one recent project.
- **Expected:** The start screen's title is in sight, and the top bar fits.
- **Actual:** Autofocus on the recent project scrolls the card, so the
  first line in sight is "result.". The Settings gear is cut at the right
  edge (x=619 of 640) (`01-first-screen`).
- **Why it matters for Halyna:** She starts with half a sentence and no
  title, so she does not know which screen this is.
- **Suggested fix:** At narrow widths stack the start screen's steps from
  the top and scroll the focus into view with `block: "nearest"`. Let the
  top bar drop its labels before it clips.
- **Size:** small fix

## What worked well

- Contrast passes everywhere I measured, in light, dark and increased
  contrast:
  - active text at least 4.71:1 (light) and 5.37:1 (dark);
  - secondary 12 px words ("Ready", "Needs you") at 5.9:1 and above;
  - icons from 3.17:1 to 17:1;
  - with `prefers-contrast: more`, icons rise to 7.3:1 or more.
- Focus rings are 2 px, in the accent colour, with an offset, and visible on
  every Tab stop I visited (except LV-9).
- At narrow widths the side now takes the centre's place instead of
  squeezing it to a sliver (concept-c A11Y-4 in part). Full carries the
  decision bar.
- After Keep the focus stays on "Kept. Undo is beside 'Kept' at the top.",
  and Undo is in sight at the top of the same column.
- Discard's question takes the focus, and its warning sits next to the
  button she pressed.
- Settings, the palette and the access menu fit at 640x400. The palette
  opens in the middle of the screen, where she is looking.
