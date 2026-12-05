# Halyna (low vision, 200% zoom): access round

Build: `main` e988bd8, headless, Playwright Chromium (playwright-core 1.63.0).
Main viewport 640x400 CSS px (a 1280x800 window at 200%), light and dark.
Also checked: 320x256 (a 1280x1024 window at 400%, WCAG 1.4.10 reflow),
853x533 (150%), 1280x800 at 100%, CSS zoom 2, a root font size of 24 px,
`prefers-contrast: more`, and `forced-colors: active` in light and dark.
Scope: the Coordinator page (giving a task, its questions and settings
card, Send), the task page (steps, the "Asks you" cards), review (Show
changes, the part chips, the diff, Keep all), the side in Full, the "Needs
you" pill, toasts, a reload. Fixtures: `small` (seeded), scripted fake agent
("Plan and add Sign in with Apple", "Fix the typo in the readme").

Method: eleven scripted walks (scratch folder, not in the repository). They
logged the boxes of the list, centre and side; every control outside the
window; every text cut by an ellipsis; whether a click point really hits a
control (`elementFromPoint`) after `scrollIntoView`; the focused element's
box after each action; the scroll chain of the Coordinator box; computed
font sizes; the contrast of every visible text node against its blended
background; and the computed styles of every `aria-pressed`,
`aria-checked` and `aria-selected` control in forced colours.

## Summary

At 200% Halyna cannot finish the main job on the Coordinator page. Once a
task has questions, the page grows taller than the window and stops
scrolling, so the Coordinator box, the open questions and "Send 1 answer"
are below the window's edge with no way to reach them, while the focus sits
there unseen. On the task page she can answer the cards and keep the work.
Each step still needs a hunt: the pinned steps leave the conversation 0 to
12 px, Show changes needs two presses and shows no diff in sight, and the
list keeps 40% of the width. At 400% (320 CSS px) the centre is 40 px wide
and nothing can be done. In forced colours the islands, glyphs, tabs and
focus rings hold up well. But every pressed toggle (Decides, the part
chips, All changes / Last step) looks exactly like the unpressed ones.

## Findings

### LV-1 blocker: At 200% the Coordinator page stops scrolling once questions wait; the box and "Send 1 answer" can't be reached

- **Area:** ui/src/centre (`Centre.svelte`, the `@media (max-height:
  520px)` block, lines 197-206), ui/src/coordinator (`Page.svelte`)
- **Steps:** 1. At 640x400, open the project. 2. Type "Plan and add Sign in
  with Apple" and press Ctrl+Enter (or give a second task, "Fix the typo in
  the readme", first). 3. Wait for "These questions wait for you". 4. Open
  the second question row, pick an answer, and try to press "Send 1
  answer". 5. Try to type the next task.
- **Expected:** The conversation scrolls. The box stays at the bottom of
  the centre, and "Send 1 answer" can be scrolled into sight and clicked.
- **Actual:**
  - Under 520 px of height, `.scroll` gets `min-height: min-content` and
    the dock may shrink. On this page the body then grows to its full
    height (`scrollHeight` 614 in a 344 px centre). The section clips it
    (`overflow: clip`), and the dock (the box) is squeezed to 0 px.
  - Nothing scrolls. The mouse wheel, `scrollIntoView` and Tab all leave
    the view as it was. "Send 1 answer" sits at y=631 in a 400 px window,
    and Playwright's click fails with "element is outside of the viewport".
  - After Ctrl+Enter the focus stays in the box at y=661 to 832, off
    screen. With two tasks the window ends at "Started a task: Fix the
    typo in the readme". Her own second message, the questions and the
    box are all gone (`lv1-coordinator-box-and-send-clipped-200pct.png`).
  - Opening the settings row moves the focus into an answer field at
    y=475, also off screen.
  - At 853x533 (150%) the box is cut by 66 px. At 1280x800 the page works.
- **Why it matters for Halyna:** She gives a task and the box she typed
  into vanishes. The questions the Coordinator waits on can't be answered
  from this page, and she does not know where her typing goes. The only
  way on is to open the task from the list and answer there.
- **WCAG:** 1.4.10 Reflow, 2.4.11 Focus Not Obscured (Minimum), 2.1.1
  Keyboard (Send can't be reached in view)
- **Suggested fix:** Limit the short-window rule to the case it was written
  for, an approval in the dock: `.centre:has([data-testid=approval-box])`
  (or a class set by the task page). Otherwise keep `.scroll { min-height:
  0 }` so the conversation scrolls and the dock keeps its height. Add an
  e2e check at 640x400 that the Coordinator box and "Send N answers" can be
  clicked after a task with questions.
- **Size:** small fix

### LV-2 blocker: At 400% (320 CSS px) the centre is 40 px wide; no task can be read or answered

- **Area:** ui/src/shell (`ListShell.svelte`, `.places` grid,
  `--list-w: 256px` below 1180 px). Still open, and now worse at 400%:
  LV-6 (2026-12-02), concept-c #4.
- **Steps:** 1. Open the project at 1280x800 and start "Plan and add Sign
  in with Apple". 2. Make the viewport 320x256 (1280x1024 at 400%).
  3. Open the task from the list.
- **Expected:** Content reflows into one column without horizontal
  scrolling. The list folds away (a drawer or a button), and the task, its
  cards and its box fill the width.
- **Actual:** The list keeps 256 px. The centre (`main "Task"`) is 40 px
  wide (`lv2-reflow-320px-centre-40px.png`). Twelve controls lie beyond
  the right edge: More, the side button, Bypass, Apply, Not now, Answer,
  "Website and phone app", "Website only", Other, Model, Add context and
  Send (x from 304 to 509 in a 320 px window). Nothing scrolls sideways
  (`main.scrollWidth` = 40). On the Coordinator page the Decides chips,
  Files, "Send 1 answer", How it runs and Start are all off screen too.
- **Why it matters for Halyna:** On a bad day she goes to 300 to 400%.
  Then she can see the list and nothing else.
- **WCAG:** 1.4.10 Reflow
- **Suggested fix:**
  - (a) Below about 760 CSS px, the list becomes a drawer over the centre,
    opened from a top-bar button (and Alt+1). Opening a row closes it.
  - (b) The list drops to a 48 px strip of status glyphs, with titles in
    tooltips. Under 480 px it hides entirely behind a top-bar button.
  - In both cases, the task header wraps its title onto its own line.
- **Size:** flow change

### LV-3 major: In forced colours a pressed or checked toggle looks exactly like the others

- **Area:** ui/src/kit (`buttons.css`, `@media (forced-colors: active)`,
  lines 156-164; `[aria-pressed="true"]`, lines 80-84), ui/src/coordinator
  (`Page.svelte` `.chips` `[aria-checked="true"]`, line 741)
- **Steps:** 1. Emulate `forced-colors: active` (dark, then light) at
  1280x800. 2. Look at the Coordinator page header: Asks you / Balanced /
  On its own. 3. Start the plan task, answer its cards and press Show
  changes. 4. Look at the part chips "apple-button" and "apple-server" and
  at "All changes / Last step".
- **Expected:** The chosen one differs in shape or system colour: a
  Highlight fill with HighlightText, a thicker border, or a check, as the
  side's tabs and the Task / Project switch already do with a Highlight
  outline.
- **Actual:** Computed in forced colours (dark):
  - "Balanced" (checked): bg `rgb(0,0,0)`. The others: transparent on the
    black canvas. All three have a white 1 px border and weight 500.
  - The pressed part chip has a fill of `rgba(0,0,0,0.13)` and the other
    one `rgb(0,0,0)`. Both have a white border, white text and no outline.
    "All changes" vs "Last step" is the same pair.
  - In the screenshot the pairs can't be told apart
    (`lv3-forced-colors-pressed-chips-identical.png`, `19-coord-fc-dark`).
  - The theme's own forced-colours rule (`theme.css` line 302) outlines
    `.seg > [aria-pressed|selected|current]` only, not `aria-checked` and
    not kit buttons outside a `.seg`.
  - The settings card's risk ("Network: allow appleid.apple.com") is told
    by red text only. In forced colours it reads as plain text.
- **Why it matters for Halyna:** At night she uses high contrast. She
  cannot see how much the Coordinator decides on its own. She also cannot
  see which part's changes are on screen before "Keep all 2", so she may
  keep a part she never read.
- **WCAG:** 1.4.1 Use of Color, 1.4.11 Non-text Contrast
- **Suggested fix:** In `buttons.css` under forced colours, style
  `:is(.btn,#kit):is([aria-pressed="true"],[aria-checked="true"])` with
  `forced-color-adjust: none; background: Highlight; color: HighlightText;
  border-color: Highlight`. Extend the `theme.css` line 302 selector with
  `[aria-checked="true"]`. Give the risk line an icon (the warning glyph)
  or a "Risk:" word, so the meaning survives without colour. Add an
  `expectAccessible`-style e2e check that pressed and unpressed computed
  styles differ under `forcedColors: "active"`.
- **Size:** small fix

### LV-4 major: At 200% the pinned steps take the task's whole body; the conversation and the cards scroll in a 0 to 12 px strip

- **Area:** ui/src/centre (`TaskCentre.svelte`, `.planned`, line 429),
  ui/src/task (`Steps.svelte`)
- **Steps:** 1. At 640x400, start the plan task and open it from the list.
  2. Answer "Website and phone app" on the second card. 3. Look for Apply
  on the first card.
- **Expected:** The steps fold to one line ("Step 4 of 4: Test the whole
  sign-in") when the window is short. The card she has to answer and its
  buttons are in sight.
- **Actual:**
  - The centre's body is 108 px tall, and the four steps take about 96 px
    of it, pinned above the conversation.
  - After the answer, the settings card scrolled under the steps. Only the
    bottom edge of Apply and the "Answer" button are visible, with no
    question text (`lv4-steps-cover-settings-card-200pct.png`).
  - The focus goes to "Answered: Website and phone app" (y=313), which is
    hidden behind the box, then to the message box.
  - The conversation never shows a full line while the steps are there
    (the 1280x800 forced-colours shot shows a line cut in half under the
    steps as well).
- **Why it matters for Halyna:** She sees an "Answer" button under a list
  of ticks. She does not know what it answers or that an Apply sits above
  it. She scrolls a 12 px strip one wheel notch at a time.
- **WCAG:** 1.4.10 Reflow, 2.4.11 Focus Not Obscured (Minimum)
- **Suggested fix:**
  - (a) Under about 520 px of height, show only the current step as one
    line, with a disclosure for the rest.
  - (b) Let the steps scroll away with the conversation instead of
    staying pinned.
  - In both cases, scroll the card that keeps the focus into view after an
    answer.
- **Size:** small fix

### LV-5 major: At 200% Show changes takes two presses and still shows no line of the diff

- **Area:** ui/src/side, ui/src/review. Still open in part: LV-1
  (2026-12-02). The decision bar is now one compact row (fixed).
- **Steps:** 1. At 640x400, let the plan task reach "Ready for review".
  2. Press "Show changes · 2" in the centre. 3. In the side that opens
  (Full), press "Show changes · 2" again. 4. Look for the diff of
  SIGN_IN.md.
- **Expected:** One press of Show changes shows the first file's diff in
  most of the height. Keep is not the only big thing in sight.
- **Actual:**
  - The first press opens the side in Full on the Changes tab with the
    summary and the same "Show changes · 2" button (`54-show-changes`).
  - The second press puts the focus on `body` (SR-2).
  - The review region is 122 px tall. "Wrote SIGN_IN.md / The agent says:
    Not checked" fills it. The SIGN_IN.md article (heading, Mark as read,
    the one added line) is below its fold. The only thing in sight is a
    2 px white edge at y=297 (`lv5-review-no-diff-in-sight-200pct.png`).
  - "Keep all 2" is the filled button at the bottom right. It keeps both
    parts, though only "apple-server" was ever chosen.
- **Why it matters for Halyna:** She presses Show changes twice and still
  sees no change. The easiest next step is Keep all, on work she has not
  read.
- **Suggested fix:**
  - Under about 520 px of height, the side's first Show changes opens the
    first unread file directly. The summary folds to one line ("Wrote
    SIGN_IN.md · Not checked").
  - The centre's Show changes should land on the same state as the side's,
    so one press is enough.
  - Move the focus to the file's heading.
- **Size:** flow change

### LV-6 major: At 200% the Coordinator's question rows are cut to about 12 characters, and opening one expands below the window

- **Area:** ui/src/coordinator (`Questions.svelte` row `.text` / `.answer`,
  lines 283-310; `Page.svelte` header)
- **Steps:** 1. At 640x400, start the plan task and stay on the Coordinator
  page. 2. Read the two rows under "These questions wait for you". 3. Click
  the second row.
- **Expected:** The question wraps and can be read in place. Opening it
  scrolls its choices into view.
- **Actual:**
  - The rows read "Network: allow appleid.appl…", "Apply", "Should Apple
    s…" and "Website and phon…" (text 122 of 513 px).
  - The opened row's radios start at y=404 in a 400 px window. Nothing
    scrolls (see LV-1), so the choices are never seen
    (`21-question-open`).
  - The page header (Decides chips, More, Files) is wider than the column:
    Files lies at x=604 to 693. The page heading "Coordinator" is 1 px wide
    (LV-6 of 2026-12-02, still open).
- **Why it matters for Halyna:** She has to answer a question she can't
  read, with a preselected answer she can't read in full either.
- **WCAG:** 1.4.10 Reflow
- **Suggested fix:**
  - Below about 520 px of column width, let the row wrap: question on one
    line or more, the preselected answer under it.
  - After opening a row, call `scrollIntoView({ block: "nearest" })` on
    its panel.
  - Let the header wrap the Decides chips onto their own row, or fold them
    into More.
- **Size:** small fix

### LV-7 minor: A larger default font changes nothing; the headless app has no own text size

- **Area:** ui/src/shell (`theme.css`, type tokens lines 112-118). Still
  open in part: LV-5 (2026-12-02). The desktop app now has Settings >
  General > Window size and Mod+= / Mod+- / Mod+0 (fixed there).
- **Steps:** 1. At 1280x800 set the root font size to 24 px (what a larger
  default font in the browser or the webview does). 2. Count font sizes on
  the Coordinator page.
- **Expected:** Text follows the person's default size.
- **Actual:** The same histogram before and after: 15 px ×18, 14 px ×12,
  13 px ×5, 12 px ×3. All tokens are px.
- **Why it matters for Halyna:** Some days she uses a large system font
  instead of zoom. Ovra ignores it, and the 12 px captions ("Needs you",
  "Asks you") stay tiny.
- **WCAG:** 1.4.4 Resize Text (met by zoom; this is the font route)
- **Suggested fix:** Define the type tokens in rem (15 px = 0.9375rem) so
  they follow the default font size. Leave layout widths in px. Check the
  narrow-width rules once with root 24 px.
- **Size:** small fix

### LV-8 minor: Toasts still land over the list, far from where she looks

- **Area:** ui/src/notify (`Notifications.svelte`, `listSpot()`). Still
  open: LV-2 (2026-12-02).
- **Steps:** 1. At 640x400, start the plan task on the Coordinator page.
  2. Press "Needs you · 1" in the top bar.
- **Expected:** No toast while the Needs you popover, the list row and the
  Coordinator page already say it. If one is needed, it sits next to the
  focus.
- **Actual:** "Plan and add Sign in with Apple: 2 changes to review ·
  Review" (104 px tall) lies over the list rows. Her focus is on the
  popover's row at the top right (`81-needs-you`). The list row and the
  popover say "Asks you · 2 questions", while the toast speaks of changes.
- **Why it matters for Halyna:** She sees only the part of the screen she
  is looking at. The toast covers the rows she uses next and says
  something else than the popover.
- **Suggested fix:** As in LV-2 of 2026-12-02: no "N changes to review"
  toast while the task's row is in sight. Below about 760 px, place the
  stack at the top of the centre, one line high.
- **Size:** small fix

### Still open (one line each)

- Still open: LV-4 (2026-12-02). "How it runs" opens upward and is cut at
  640x400. "Coordinator" (y=185) and "One agent" (y=229) are not hittable
  (`elementFromPoint` misses them); only "In my folder" and "Research
  only" are.
- Still open: LV-7 (2026-12-02). A reload with a task open lands on the
  Coordinator page.
- Still open: LV-11 (2026-12-02). On the start screen at 640x400 the
  Settings button lies at x=619 to 661, cut by the window edge.
- Still open: LV-6 (2026-12-02), at 200%. List rows cut the title to 9
  characters and the state to "Ready for r…". The task title in the
  header reads "Plan and add Sign in w…".

## What worked well

- Forced colours hold the structure:
  - the islands get a CanvasText border;
  - status glyphs keep their shapes (the "?" dot, the check, the dashed
    ring of the running step);
  - the open task row and the side's selected tab get a Highlight outline;
  - focus rings show on every stop I visited;
  - the diff keeps its "+" sign and a bar.
- `prefers-contrast: more` works where it is needed. The step count "3/4",
  the lowest text in normal mode (3.05:1 light, 2.96:1 dark, see CV-4),
  rises to 5.18:1 and 5.65:1. All other measured text is 5.2:1 or more in
  every mode.
- The review decision bar at 200% is now one row (More, then one filled
  button). The 2026-12-02 problem of three stacked rows (LV-1, LV-10) is
  gone, and "Kept all 2 parts." appears where she pressed Keep.
- At 200% the side opens in Full with icon tabs and "Back to the task",
  instead of squeezing the conversation.
- On the task page at 200% the card buttons (Apply, "Website only") and
  the message box can be scrolled to and clicked.
- The "Needs you" popover opens right under the pill she pressed, and its
  row takes the focus.
- The desktop app now has a window size (Settings > General, Mod+= / Mod+-
  / Mod+0), the route she knows from every other app.
