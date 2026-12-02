# Iryna (accessibility user): concept C "new window"

Build: d94586a plus the local `ListShell.svelte` start-screen fix, headless,
Chromium 158.0.8127.36, 1280x800 (also 1440x900, 1100x700, 1024x768, and
640x400 / 512x384 as 200% zoom of 1280x800 / 1024x768).
Scope: the new window (`ListShell`, list, Coordinator page and quick box,
centre, side, decision bar, top bar, first run, Settings), light and dark,
`forced-colors: active`, `prefers-reduced-motion: reduce`,
`prefers-contrast: more`. Fixtures: `small` (seeded), fake agent.

Method: Playwright scripts in a scratch folder. They log every change of every
live region (MutationObserver on `[aria-live]`, `role=status|alert|log`). They
run axe-core 4.11.4 with the same rule set as `expectAccessible`
(`region` off) in each state. They compute text contrast from computed
styles, list targets under 24x24 px, walk the page with Tab and record focus
and its ring, and check for clipped or off-screen controls at 640x400.

## Summary

Iryna can start a task, open it, show the changes and keep them with the
keyboard and a screen reader. The landmarks are there (nav "Tasks", main,
aside), contrast passes everywhere I measured, and the quick box and Settings
handle focus well. The serious problems are in what she hears and where focus
goes after an action:

- Discard asks for confirmation without saying so.
- Undo drops focus to the page and says nothing.
- The spoken "Needs you" count does not match the list heading.
- One Enter in the Coordinator box sets off a burst of four to six
  announcements in an unstable order.

At 200% zoom the task centre has no room left for the conversation. The side,
toast and Full view put things over the focused element or keep covered
controls in the Tab order. It works, but she has to keep checking with the
mouse or by re-reading the page whether something happened.

## Findings

### A11Y-1 major: Discard on a part opens a silent confirmation; focus stays on the now-disabled Discard

- **Area:** ui/src/review (`DecisionBar.svelte`)
- **Steps:** 1. Start "Write release notes for the README" and wait for the
  parts. 2. Open the part "tests" in the list. 3. Activate Discard (Tab to it,
  Enter).
- **Expected:** The action and its result are announced. If a confirmation
  is really needed, focus moves to it ("Discard for good") and the warning is
  read out.
- **Actual:** "Discard removes the changes from its copy. This cannot be
  undone." and the buttons "Discard for good" and "Cancel" appear above the
  bar. Focus stays on Discard, which is now `aria-disabled="true"`, and
  nothing reaches a live region: the live-region log is empty after the
  press. The next screen reader output is a toast. A toast then landed over
  that row (`toast-covers-focused-discard-1280-light.png`). This also breaks
  the owner's "act at once with Undo, no Are you sure" rule for parts.
- **Why it matters for Iryna:** She presses Discard, hears nothing and
  presses again. The button is now disabled, so she cannot tell whether the
  changes were thrown away.
- **Suggested fix:** Make Discard act at once with Undo for parts too, as for
  the person's folder. Until then, put the confirmation in a
  `role="alert"` (or `announce()` the sentence) and move focus to "Discard
  for good". When Cancel is pressed, return focus to Discard. (small)

### A11Y-2 major: Undo after Keep loses focus and announces nothing

- **Area:** ui/src/review (`UndoDecision.svelte`, `open-review.svelte.ts`)
- **Steps:** 1. Open part "docs", Show changes, then Keep (button or
  Ctrl+Shift+K). Focus moves to "Kept. Undo is beside "Kept" at the top."
  (good). 2. Tab to "Undo" in the header (23 Tabs from that line, through the
  side and the top bar) and press Enter.
- **Expected:** "Undone. Write the docs notes is ready for review again.",
  and focus on the decision bar's first button or the task's state.
- **Actual:** Focus goes to `<body>`. The only announcement is "Needs you:
  3." from the top-bar count, which does not say what happened. The Undo
  button is gone, so the next Tab starts at the top of the window.
- **Why it matters for Iryna:** Undo is the safety net that replaces
  confirmations in this design. If it is silent and drops focus, she has to
  explore the page again to learn whether her keep was taken back.
- **Suggested fix:** In `OpenReview.undo()` (or `UndoDecision`), call
  `announce()` with what was undone. Before the button unmounts, focus the
  dock's primary button (Show changes or Keep). (small)

### A11Y-3 major: Spoken "Needs you" count disagrees with the list, and one Enter sets off a burst of announcements

- **Area:** ui/src/needs (`NeedsButton.svelte`), ui/src/coordinator
  (`Page.svelte`), ui/src/notify
- **Steps:** 1. On the Coordinator page, type a task and press Enter.
  2. Listen to (log) the live regions for 2 s.
- **Expected:** One clear line: 'Started "Write release notes for the
  README".' Then, if something waits, a count that matches the list's
  "Needs you" heading.
- **Actual:** Logged within about 0.7 s, in this order on one run:

  ```
  1.0s announcer  Started "Write release notes for the README".
  1.1s announcer  Needs you: 1.
  1.1s role=log   (Started line added to the conversation)
  1.4s announcer  Needs you: 3.
  1.4s toast      Write release notes for the README: 3 changes to review Review
  ```

  On another run "Needs you: 2", "Needs you: 3" and the toast came before
  "Started". The one polite announcer replaces its text each time (`{#key}`),
  so a screen reader may drop the earlier lines. The `role="log"`
  conversation reads the "Started" line a second time, and then "These wait
  for you". The spoken count ("Needs you: 3", also the top-bar button
  "Needs you · 3") counts parts. The list heading she reaches with H says
  "Needs you · 1" (it counts tasks). This confirms the starter's 3-vs-1
  observation, and it is spoken, not only shown.
- **Why it matters for Iryna:** She hears "3", finds 1 under the heading and
  wonders what she missed. The speech after each task start is noise, and
  sometimes the one line she needs ("Started") is cut.
- **Suggested fix:** Use one count for both the top bar and the list (tasks,
  with parts said as "3 parts"). Debounce the count announcement (for
  example 1 s, announce only the last value) and skip it while a "Started"
  line is pending. Do not announce "Started" twice: either drop the
  `announce()` in `Page.svelte` while the conversation log is on screen, or
  make the conversation `aria-live="off"` and keep the announcer. Toasts for
  the task just started can stay quiet for the first seconds.

### A11Y-4 major: At 200% zoom the task has no room for its conversation, and the side is not hidden

- **Area:** ui/src/shell (`ListShell.svelte` breakpoints), ui/src/centre,
  ui/src/side
- **Steps:** 1. Set the viewport to 640x400 (1280x800 at 200%). 2. Open a
  part. 3. Open a part whose side was open before, or open the side.
  4. Repeat at 512x384 (a 1024 px window at 200%) and at 1024x768 without
  zoom.
- **Expected:** The layout reflows (WCAG 1.4.10). The list collapses or
  becomes a drawer, and the side is hidden below 1100 px as the spec's risk
  table says ("1100 hides the side"). The conversation keeps a usable height.
- **Actual:**
  - At 640x400 the list keeps 256 px (40% of the width). The task's header
    and dock fill the whole centre, and the conversation gets 0 px
    (`zoom200-task-no-conversation-640x400.png`).
  - On the Coordinator page the conversation box is 360x76 px.
  - A remembered open side squeezes the task centre to about 30 px. Title,
    Changes, Discard, Ask for changes and Keep are clipped by
    `section.centre`, so "Changes" cannot be clicked
    (`zoom200-side-squeezes-task-640x400.png`).
  - At 512x384 the side's own Terminal tab and its headings go off-screen.
  - At 1024x768 the side still opens beside the task. Its summary wraps into
    a column about 120 px wide ("comman / d ran."), and its tabs wrap onto
    two rows.
- **Why it matters for Iryna:** She works at 200% every day. Today she can
  read either the header and buttons or nothing. The agent's conversation is
  gone unless she zooms out.
- **Suggested fix:** Add a narrow breakpoint (about 760 px CSS width):
  - The list becomes a toggleable drawer, and the centre takes the full width.
  - The side opens only as Full over the centre, never beside it. Do the same
    below 1100 px, as the spec says.
  - The centre header's facts wrap into the scrolling area, so header plus
    dock never take more than about 50% of the height.

### A11Y-5 major: Full and Half side are a dialog that is not modal; Tab walks into controls hidden under it

- **Area:** ui/src/side (`Side.svelte`), ui/src/shell
- **Steps:** 1. Open a task's changes. 2. Choose "Full". 3. Press Tab 25
  times.
- **Expected:** Either a modal dialog (`aria-modal="true"`, the window
  underneath `inert`, focus kept inside), or no dialog role and no covered
  controls in the Tab order.
- **Actual:** `role="dialog"` without `aria-modal`. After the dock's Keep,
  Tab goes to the toast and then `<body>`. It then reaches the top bar and the
  list rows "docs Ready", "Earlier tasks" and "Settings Ctrl+,", which are
  under the Full overlay and invisible (`side-full-1280-light.png` shows the
  list fully covered). The step-back button's accessible name is "Half Esc"
  because its `<kbd>` is not `aria-hidden`.
- **Why it matters for Iryna:** Focus she cannot see (WCAG 2.4.11 Focus Not
  Obscured). With the screen reader, she is told she is in a dialog but can
  leave it with Tab, without knowing she did.
- **Suggested fix:** While the side is Half or Full, set `inert` on the
  covered places (list and centre) and `aria-modal="true"` on `.over`, and
  return focus to the opener when it closes. Mark the `<kbd>Esc</kbd>` as
  `aria-hidden="true"` and add `aria-keyshortcuts="Escape"`. (small)

### A11Y-6 major: Toasts cover the centre header and the focused button

- **Area:** ui/src/notify (`Notifications.svelte`), ui/src/shell (where it is
  mounted)
- **Steps:** 1. Start a task. When its parts are ready, a "3 changes to
  review" toast appears. 2. Open a part. 3. Send a second task with Alt+N
  while focus is on Discard.
- **Expected:** Toasts never cover the focused element or the task's title
  and state.
- **Actual:**
  - At the top, the toast covers the task title ("Write the te…"), the state
    line and the side's "Changes" tab.
  - The next toast appears at the bottom, right over the focused Discard
    button and the confirmation line
    (`toast-covers-focused-discard-1280-light.png`).
  - axe could not check the toast's contrast because of the overlap.
  - Its "Review" and "Dismiss notification" are reached by Tab after the side
    and are in no landmark.
  - This confirms the starter's observation.
- **Why it matters for Iryna:** At high zoom a toast covers a larger share of
  the screen. She loses the place she was reading or acting on.
- **Suggested fix:** In the new window, give toasts a fixed spot that does
  not overlap the centre header or the dock, for example bottom left over the
  list foot. Skip a toast for the task that is on screen (its row and header
  already say it), and put toasts in a labelled region ("Notifications").

### A11Y-7 major: "Earlier tasks" in the list does nothing

- **Area:** ui/src/shell (`ListShell.svelte`), ui/src/list
- **Steps:** 1. In the list's foot, activate "Earlier tasks" (click or
  Enter).
- **Expected:** Earlier tasks open in the centre (spec section 3), and focus
  moves to their heading or search.
- **Actual:** Nothing happens. No announcement, focus stays on the button,
  and the centre still shows the task. `List.svelte` runs the command
  `agents.history`, which only `Shell.svelte` and `Board.svelte` register;
  `ListShell.svelte` does not.
- **Why it matters for Iryna:** A button that does nothing and says nothing
  looks like her screen reader failed. She cannot reach archived work.
- **Suggested fix:** Register `agents.history` in `ListShell` to open
  Earlier tasks in the centre, and add an e2e assertion that the button
  changes the centre. (small)

### A11Y-8 minor: In forced colours the open row and the current Coordinator row are not marked

- **Area:** ui/src/list (`Row.svelte`, `List.svelte`)
- **Steps:** 1. `page.emulateMedia({ forcedColors: "active" })`, light or
  dark. 2. Open part "docs".
- **Expected:** The open row (`aria-current="page"`) has a visible mark.
- **Actual:** The selected row's background is forced to Canvas, the same as
  every other row, and its `::before` bar is forced to Canvas too
  (`forced-color-adjust: auto`). The Coordinator row's current ring is a
  `box-shadow`, which is dropped. Nothing shows which item is open
  (`forced-colours-no-selected-row-light.png`). The keyboard focus ring
  stays visible (good).
- **Why it matters for Iryna:** On Windows High Contrast she cannot see where
  she is in the list.
- **Suggested fix:** Add `@media (forced-colors: active)` rules:
  `.row[aria-current="page"] { outline: 2px solid Highlight }`, and give the
  `::before` bar `forced-color-adjust: none; background: Highlight`. Do the
  same for `.coordinator[aria-current="page"]`. (small)

### A11Y-9 minor: The Coordinator conversation `<ol role="log">` breaks list semantics (axe serious in every Coordinator state)

- **Area:** ui/src/coordinator (`Page.svelte`)
- **Steps:** 1. Open a project. 2. Run axe on the Coordinator page, empty or
  with a task, in light, dark or `contrast: more`.
- **Expected:** 0 violations, as the task, side, quick box and part states
  have.
- **Actual:** `listitem` (serious) on every `<li>` (`.said`, `.you`,
  `li[data-entry]`, `li[data-testid="coordinator-waits"]`) and
  `aria-allowed-role` (minor) on `ol`. The role replaces the list, so screen
  readers lose "list, 4 items".
- **Why it matters for Iryna:** She cannot jump message by message with the
  list commands or hear how long the conversation is.
- **Suggested fix:** Put `role="log" aria-label="Conversation with the
  Coordinator"` on a wrapping `<div>` and keep a plain `<ol>` inside. Add
  `expectAccessible` for the Coordinator page in e2e (spec J4). (small)

### A11Y-10 minor: Landmark and heading names repeat or say little; the side has no heading

- **Area:** ui/src/shell (`ListShell.svelte`), ui/src/centre
  (`Centre.svelte`), ui/src/side, ui/src/coordinator
- **Steps:** 1. List the landmarks and headings on the Coordinator page, in
  a task, and with the side open.
- **Expected:** Each landmark is named once by what it holds. The side
  starts with a heading. The Coordinator page has headings for its parts.
- **Actual:**
  - Coordinator page: landmarks `main "Coordinator"` > `region
    "Coordinator"`, so the name is read twice. Headings are only H1 "Ovra"
    (hidden), H2 "Needs you · 1" and H2 "Coordinator". "These wait for you"
    is not a heading.
  - Task: `main "Task"` > `region "Write the docs notes."`.
  - Side open: `aside "What this task touches"` has no heading, and its H3
    "What was done" and "Checked" read as sub-parts of the task's H2.
  - With the side open there are also extra regions: `nav "Changed files"`,
    `region "Summary"`, `region "What was done"` and `region "Checked"`.
- **Why it matters for Iryna:** Landmark and heading lists are how she moves.
  Repeated names and missing headings make each jump take two steps.
- **Suggested fix:**
  - Drop `aria-label` on `<main>`, or name it by its content and drop the
    inner `aria-labelledby` region.
  - Give the side a visually hidden H2 ("Changes of <task>").
  - Make "These wait for you" an H3.
  - Remove the region role from the side's summary sections; they already
    have headings.

### A11Y-11 minor: After opening a project, focus is on the page body and the box is 11 Tabs away

- **Area:** ui/src/shell (`ListShell.svelte`), ui/src/coordinator
- **Steps:** 1. On the start screen, Tab to "demo-app" (5 Tabs) and press
  Enter. 2. Find the Coordinator box.
- **Expected:** The window opens on the Coordinator (spec), with focus in
  "Tell the Coordinator what to do" or on the page's heading.
- **Actual:** `document.activeElement` is `<body>`. Reaching the box takes
  11 Tabs: five top-bar buttons, the Coordinator row, Earlier tasks,
  Settings, the Coordinator header's "New tasks: Edit files" (the same
  button as in the top bar, so it is announced twice), then the box.
- **Why it matters for Iryna:** With RSI, every one of those 11 presses
  counts, on the most common action in the app.
- **Suggested fix:** When a project opens (and on `openCoordinator()` from
  the list), focus the box. Drop the duplicate access chip from either the
  top bar or the Coordinator header. (small)

### A11Y-12 minor: List rows have no structure for screen readers

- **Area:** ui/src/list (`List.svelte`, `Row.svelte`)
- **Steps:** 1. Focus the Coordinator row and press Down five times.
- **Expected:** Each row says what it is and where it belongs, for example
  "docs, part of Write release notes, Ready for review, 2 of 4".
- **Actual:** The names are "Write release notes for the README Ready for
  review · waiting 1 min", then "docs Ready", "tests Ready" and "lint
  Ready". Parts do not name their task, and rows are plain buttons with no
  list or position. "waiting 1 min" is read 2 seconds after the start
  (confirms the starter). The Coordinator row's shortcut is only in `title`
  and an `aria-hidden` `<kbd>`; it has no `aria-keyshortcuts`. Arrow keys,
  Home and End, roving tabindex and `aria-current` all work (good).
- **Why it matters for Iryna:** With two split tasks she hears "docs Ready"
  twice and cannot tell which task it belongs to (seen at 1280 with two
  split tasks).
- **Suggested fix:** Give part rows `aria-describedby` pointing to the parent
  title, or an `aria-label` of "<part>, part of <task>, <state>". Wrap each
  group's rows in `role="list"` / `role="listitem"`. Add
  `aria-keyshortcuts="Alt+N"` (or the live form) to the Coordinator row.
  (small)

### A11Y-13 minor: Settings dialog has a list error and unnamed landmarks

- **Area:** ui/src/settings
- **Steps:** 1. Press Ctrl+, in the new window. 2. Run axe.
- **Expected:** 0 violations.
- **Actual:** `list` (serious): `#settings-panes > ul` contains a direct
  `[role=separator]` child. Inside the dialog, the landmarks include an
  unnamed `aside ""` and `header ""`. Esc returns focus to where it was
  (good).
- **Why it matters for Iryna:** The pane list reads with a wrong item count,
  and unnamed landmarks add noise in the dialog.
- **Suggested fix:** Put the separator inside an `<li role="presentation">`,
  or split the list in two. Name the aside "Settings panes" or make it a
  `div`. (small)

### A11Y-14 minor: Top bar overlaps itself at 200% zoom

- **Area:** ui/src/shell (`TopBar.svelte`)
- **Steps:** 1. Set the viewport to 640x400. 2. Look at the top bar.
- **Expected:** The project switcher, Needs you and search stay readable,
  wrapping or folding into icons.
- **Actual:** "Needs you · 3" sits over the project name and the search
  field: the project name is gone, and the search reads "…un Ctrl+K". The
  project switcher's hit area shrinks to 16x34 px, the only target under
  24 px found in any state (see `zoom200-side-squeezes-task-640x400.png`,
  top).
- **Why it matters for Iryna:** At her zoom she cannot see which project is
  open.
- **Suggested fix:** Below about 760 px, show the search as an icon button
  and let the project name truncate with `min-width: 0`, rather than placing
  the Needs button over it.

### A11Y-15 polish: Repeated, vague button names on the Coordinator page

- **Area:** ui/src/coordinator
- **Steps:** 1. Start two tasks. 2. List the buttons on the Coordinator page.
- **Expected:** Names that make sense out of context.
- **Actual:** Each "Started …" line has a button named only "Open". With two
  tasks the button list shows "Open, Open". The waits list's "Review" is
  fine, because its row names the task.
- **Why it matters for Iryna:** In the elements list, "Open" twice tells her
  nothing.
- **Suggested fix:** Set `aria-label="Open <task title>"` on those buttons.
  (small)

## What worked well

- **Contrast passes in both schemes, including the warm colour:**

  | Element                                                         | Light          | Dark           |
  | --------------------------------------------------------------- | -------------- | -------------- |
  | "Needs you · 1" heading and warm state words                    | 5.90:1         | 9.19:1         |
  | Warm words on the selected row                                  | 5.19:1         | 7.43:1         |
  | Warm words on a hovered row                                     | 6.69:1         | 8.72:1         |
  | Quiet status lines ("Tell it what to do", "Coordinator" labels) | 5.18 to 5.89:1 | 5.65 to 6.98:1 |
  | Toast text                                                      | 13.25:1        | 10.69:1        |
  | Toast "Review"                                                  | 5.09:1         | 6.29:1         |
  | Placeholder                                                     | 5.89:1         | 6.98:1         |

  `prefers-contrast: more` adds no new axe failures.
- **axe found 0 violations** on the task, part, side, after-keep and quick
  box states, in light and dark.
- **Target sizes are good:** every visible control was at least 24x24 px at
  1280, with 12 to 34 controls per state.
- **Focus is visible on every Tab stop:** a 2 px ring (rgb(0, 99, 135) in
  light, rgb(228, 231, 236) in dark), and still visible in forced colours.
  The textareas show their ring on the surrounding box.
- **The list keyboard model works:** Up, Down, Home and End, one Tab stop,
  Enter opens, and `aria-current="page"` marks the open row. Alt+J (Mod+J)
  focuses the next waiting row.
- **Show changes by keyboard moves focus to Keep changes.** Ctrl+Shift+K
  keeps, and focus lands on the `role="status"` line "Kept. Undo is beside
  "Kept" at the top.", which is a good pattern.
- **The quick box (Alt+N) is done right:** a named dialog, focus in the box,
  a `role="status"` line "Started … Its answer waits in the Coordinator. Esc
  closes this box.", and Esc returns focus to where it was. Settings also
  returns focus on Esc.
- **Esc on the side returns focus** to the header's "Changes 1" button.
- **Reduced motion:** with `reduce`, nothing on screen has an animation or a
  transition longer than 0.2 s, and the working glyph stops spinning.
- **Warm states are never colour alone:** every warm row also carries a word
  ("Ready for review", "Ready"), and the group has a shield icon.

## Screenshots

In `/tmp/claude-0/ux/accessibility/keep/`:

- `discard-confirm-silent-1280-light.png`: the confirmation that appears
  silently after Discard on a part (A11Y-1).
- `toast-covers-focused-discard-1280-light.png`: a toast over the focused
  Discard and the confirmation line (A11Y-1, A11Y-6).
- `zoom200-task-no-conversation-640x400.png`: a task at 200%, no
  conversation left (A11Y-4).
- `zoom200-side-squeezes-task-640x400.png`: a task at 200% with the side
  open, centre about 30 px wide, overlapping top bar (A11Y-4, A11Y-14).
- `forced-colours-no-selected-row-light.png`: forced colours, the open part
  "docs" not marked (A11Y-8).
- `side-full-1280-light.png`: Full side covering the list that is still in
  the Tab order (A11Y-5).
