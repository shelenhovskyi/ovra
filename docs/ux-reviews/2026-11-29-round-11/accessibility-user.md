# Iryna (accessibility user): Round 11 (2026-11-29)

Build: b2673db on main (f20c108 plus the disabled-button grey in
`ui/src/kit/buttons.css`), headless, Playwright Chromium 158.0.8127.36,
1280x800. Also 1024x768, and 640x400 and 512x384 (200% zoom of a 1280x800 and a
1024x768 window). Light and dark colour schemes, `forced-colors: active`
(dark) and `prefers-reduced-motion: reduce`.
Scope: the new design. That covers the Tasks | Code switch, the task list in
sections with status glyphs, the open task in the centre, the compact approval
card (Details, Deny and explain…, Deny, Allow, the No sandbox chip), the
Summary block and the Keep / Discard bar inside the task, the Settings modal's
Safety levels, and the first run with New project. Fixtures: `small`, seeded
and unseeded. The scripted fake agent ran every script. Tasks whose names
start with "Checkpoint" write a file in a separate copy, so they give a real
diff to Keep or Discard. "Write a README.md" gives the Done / Checked / Left
summary. A MutationObserver logged every change inside `aria-live`,
`role=status` and `role=alert`, as a stand-in for what a screen reader says.
Contrast was computed from computed styles, with parent backgrounds blended
in. The scripts (s1 to s16) are in a scratch folder and are not committed.

## Summary

Iryna can do the whole journey by keyboard and screen reader: open a project,
start a task, answer its approvals with Alt+Shift+A and Y, and Keep or Discard
the result. The approval card is the best part of the new design. The worst
problems are at the end and in Settings:

- After Keep changes or Discard, focus falls to the page body and nothing is
  announced.
- In Safety, moving through the levels with the arrow keys saves each level
  as it passes, including "Work on its own".
- At 200% zoom, the Keep bar and the diff are hidden under the task's header
  while Keep has focus.
- An approval that arrives while its card is on screen is announced only as
  "Needs you". After she answers, an assertive "… needs approval" flashes for
  the request she just answered.

Text contrast, visible focus and reduced motion are good in both themes. The
problems are in focus handling, live announcements and narrow layouts.

## Findings

### A11Y-1 major: Keep changes and Discard drop focus on the page body and say nothing

- **Area:** ui/src/inbox (`TaskDecision.svelte`); ui/src/agents (`AgentsPanel.svelte`, where the bar is mounted)
- **Steps:** 1. Open `demo-app` and choose Separate copy in the mode menu
  (Tab from the task box, Enter, ArrowDown, Enter). 2. Start "Checkpoint the
  notes" and allow its Write with Alt+Shift+A and Y. 3. When the task is done,
  press Shift+Tab 6 times from the Reply box to reach "Keep changes", then
  press Enter. 4. Repeat with "Discard…" and then "Discard the changes".
- **Expected:** Focus stays in the task, for example on the task heading or
  on a "Kept: 1 file is in your project" line with `tabindex="-1"`, and a
  polite region says "Kept." or "Discarded." The code already sets
  `said = "Kept."` for this.
- **Actual:** The decision section unmounts as soon as the review closes, so
  `said` is never shown. `document.activeElement` is `BODY` after Keep ("after
  Enter focus: BODY") and after Discard ("after confirm focus: BODY"). The
  live log is empty for both. The only change on screen is that the bar
  disappears and the row moves from "Ready for review" to "Done"
  (`o6/41-after.png`). The "is done: 1 file changed. Review" toast stays, so
  the only words left still ask her to review.
- **Why it matters for Iryna:** This is the step where she decides about her
  code, and she cannot tell whether it worked. With focus lost, the next Tab
  starts again from the title bar.
- **Suggested fix:** Keep the result line in a container that outlives the
  decision. For example, the task view owns a polite region that it fills
  from TaskDecision's `onkept` and `ondiscarded` callbacks. After the answer,
  move focus to the task heading (`h3`, `tabindex="-1"`) or to the Reply box.
  Add a component test that checks `document.activeElement` and the region's
  text after Keep and after Discard.

### A11Y-2 major: Safety levels are saved as the arrow keys pass over them, and the risk warning is not announced

- **Area:** ui/src/settings (`SafetyPane.svelte`)
- **Steps:** 1. Press Ctrl+, and open Safety (Enter on it in the pane list).
  2. Tab to the radio group "How freely can Claude work here?" and press
  ArrowDown twice to hear the other two options.
- **Expected:** Listening to the options does not change anything. The level
  changes only when she confirms it (Space, or an Apply button). When a level
  that loosens safety is chosen, she hears the warning.
- **Actual:** Each ArrowDown checks the next radio and fires `onchange`. The
  log shows two `policy.set` frames, first with `ask_commands: true` and then
  without it, so "Work on its own" is saved after two arrow presses. The
  warning "A harmful instruction in a file could then run unseen…" appears in
  a plain paragraph. It is not a live region and not linked to the radio, so a
  screen reader does not read it (`o12/74-own.png`, live log empty).
- **Why it matters for Iryna:** Arrowing through a radio group is how a
  screen reader user reads it. Here, reading the options turns on the least
  safe level, and nothing tells her so.
- **Suggested fix:** Save on a confirmed choice, not on every `change`.
  Options: track the checked radio locally and save on Space, Enter or a
  click; or use an "Apply" button; or, for "Work on its own" only, ask in a
  confirm dialog. Give the warning `role="status"` or put it in the radio's
  `aria-describedby`, so it is read with the option. Add a test that two
  ArrowDowns send no `policy.set`.

### A11Y-3 major: at 200% zoom, the focused Keep changes and its diff are hidden under the task's header

- **Area:** ui/src/agents (the task view's header, Summary and transcript scroller); ui/src/inbox (`TaskDecision.svelte`)
- **Steps:** 1. Make the window 640x400 (200% of 1280x800) or 512x384 (200%
  of 1024x768). 2. Run "Checkpoint the notes" in a separate copy to the end.
  3. From the Reply box, press Shift+Tab 6 times to reach "Keep changes".
- **Expected:** The focused button and the diff it keeps scroll fully into
  view (WCAG 2.4.11, focus not obscured).
- **Actual:** At 640x400, only the lower half of the button row shows, cut
  by the sticky "‹ Tasks / Archive" header, and the diff and "1 file · +1 −0"
  are hidden (`o9-640/65-640-keepfocus.png`). At 512x384, the focused Keep
  changes is not visible at all. `elementFromPoint` at its centre returns the
  transcript's "Wrote one.txt" summary, and at its top the back button
  (`o10-512/keep.png`). In the done state, the task title "Checkpoint the
  notes Done" is also drawn under "Wrote one.txt"
  (`o9-640/64-640-done.png`). At 640 and 512 px, the title bar's project
  switcher shrinks to its chevron (x 20 to 36), so the project name is gone.
- **Why it matters for Iryna:** She works at 200%. Keep waits until the diff
  "has been on screen", but on her screen the diff is never visible, and the
  button she is about to press is hidden behind other content.
- **Suggested fix:** Give the task's sticky header a
  `scroll-margin`/`scroll-padding-top` equal to its height on the scroller,
  so focused items stop below it. Or, below about 700 px, let the header
  scroll with the content. Check the stacking of the Summary block against
  the transcript (z-index or a stray `position: sticky`). For the switcher,
  keep at least the first word of the name, or let the search field shrink to
  its icon. Add a layout test at 640x400 that focuses Keep and checks that its
  box is inside the visible part of the scroller.

### A11Y-4 major: a new approval is announced only as "Needs you" while its card is on screen

- **Area:** ui/src/approvals (`Approvals.svelte`); ui/src/notify (`Notifications.svelte`, `cardInSight`)
- **Steps:** 1. Start "Fix the typo" in the folder. Focus moves to the Reply
  box. 2. Wait for the request "Run ls -la".
- **Expected:** One short polite announcement says what is asked and how to
  reach it: "Fix the typo asks: Run ls -la. Alt+Shift+A to answer."
- **Actual:** The only spoken change is the task's `role=status`: "Working",
  then "Needs you" (s3 live log). The approvals toast, which does say "needs
  approval: Run ls -la", is not rendered while a card is "in sight"
  (`cardInSight()`), and that is a visual test. The heading "Approvals (1
  waiting)" is not live. A screen reader user has to guess that "Needs you"
  means an approval and not a question.
- **Why it matters for Iryna:** Approvals are the one thing she has to act
  on. "In sight" for sighted people is not "heard" for her.
- **Suggested fix:** Keep the visual toast rule, but always put one line in
  a polite, visually hidden region when a request arrives: who asks, the
  card's title and the key. Approvals already has `p.notice[aria-live]`,
  which could take it.

### A11Y-5 minor: right after Allow or Deny, an assertive "… needs approval" flashes for the request just answered

- **Area:** ui/src/notify (`Notifications.svelte`); ui/src/approvals
- **Steps:** 1. Start "Fix the typo". 2. Alt+Shift+A, then Y. 3. Later, on
  "Edit README.md", press Shift+N, type a reason and press Ctrl+Enter.
- **Expected:** Nothing about the request she just answered. At most "Allowed"
  or "Denied".
- **Actual:** At the moment of each answer, the `aria-live="assertive"` toast
  region gets "Fix the typo needs approval: Run ls -la Review" and is emptied
  about 2 ms later. This happened in three runs, after Allow and after Deny
  (s4: 4290 ms and 9695 ms, s14: 6878 ms). While the card unmounts,
  `cardInSight()` is false for a moment, before the queue drops the request.
  Whether NVDA or VoiceOver speaks a 2 ms insertion varies, but Chromium does
  fire the live event. The trailing "Review" is the toast button's label,
  read as part of the sentence.
- **Why it matters for Iryna:** An interrupting voice that says the request
  still needs approval, right after she answered it, makes her go back and
  check.
- **Suggested fix:** Drop the request's toast when the answer is sent, before
  the card unmounts, or check `queue.pending` rather than the DOM. Keep the
  action's label out of the live text (`aria-hidden` on the button text inside
  the live region, or a separate sr-only sentence).

### A11Y-6 major: opening a project, and the task's back button, leave focus on the page body

- **Area:** ui/src/shell (start screen, `open-folder.ts`); ui/src/agents (the task's "‹ Tasks" button)
- **Steps:** 1. First run: "Type a path instead", type the path of `small`,
  Enter. 2. Or, with `small` seeded, press Enter on the focused Recent row.
  3. In an open task, Tab to "‹ Tasks" and press Enter.
- **Expected:** After a project opens in Tasks, focus goes to "Describe a
  task" (the one thing to do there) and "demo-app opened" is announced. After
  "‹ Tasks", focus goes to the task's row in the list.
- **Actual:** `activeElement` is `BODY` in all three cases ("after Enter
  path: BODY", "after open focus: BODY", "after back: BODY"). No live text
  except "Connected". From the body, the composer is four Tab presses away (1
  thing to check, Keep awake, History, then the box). There are also two
  buttons named "Tasks" (the view switch and the back button), so a buttons
  list cannot tell them apart.
- **Why it matters for Iryna:** These are the first and the most common moves
  in the new home, and each one leaves her with no position and no feedback.
- **Suggested fix:** After `projects.open` resolves in Tasks, focus
  `#agent-prompt` and set a polite "Opened demo-app". In the back button's
  handler, focus the row of the task that was open (`tick()`, then focus).
  Rename the back button "Back to tasks", or give it `aria-label="All tasks"`.
  Add tests on `activeElement`.

### A11Y-7 minor: which view is on (Tasks or Code) is shown only by a 1.1:1 pill, and not at all in forced colours

- **Area:** ui/src/focus (`ViewSwitch.svelte`)
- **Steps:** 1. Look at the title bar's Tasks | Code switch in light, dark,
  and forced colours.
- **Expected:** The pressed button stands out at 3:1 or more (WCAG 1.4.11),
  and still does in forced colours.
- **Actual:** The pressed pill is `--s2` on a `--s1` track: 1.13:1 in light
  (#fff on #eef1f4) and 1.06:1 in dark. The label changes from `--text-2` to
  `--text`. The component has no `forced-colors` rule, so in forced colours
  "Tasks" and "Code" look the same (`o11-forced/62-1280-approval.png`).
  Screen readers get `aria-pressed`, which is good.
- **Why it matters for Iryna:** At 200% with low vision she uses the switch
  to know where she is, and it does not tell her.
- **Suggested fix:** Give the pressed button a 1px border in `--text-2`, or a
  bold label plus an underline. Add `@media (forced-colors: active) {
  button[aria-pressed="true"] { border: 1px solid Highlight; } }`, or use
  `forced-color-adjust: none` with `Highlight`/`HighlightText`.

### A11Y-8 minor: the new disabled grey is hard to see: label 3.3 to 3.5:1, capsule 1.06 to 1.13:1

- **Area:** ui/src/kit (`buttons.css`)
- **Steps:** 1. Look at "Start" with an empty task box, and "Send later" or
  "Send" with an empty Reply, in both themes.
- **Expected:** The commit's aim is that the capsule shows on any surface.
  For Iryna, she must still be able to read the label to know which button is
  waiting.
- **Actual:** The label (`--text-3`) is 3.48:1 in light (#788190 on the
  blended #eff1f4) and 3.26:1 in dark (#6a727e on #1f222a). The capsule
  against the composer is 1.13:1 in light (on white) and 1.06:1 in dark (on
  `--s2`), and 1.05:1 on `--s1`. So the capsule is still close to invisible
  for low vision. Disabled controls are exempt from WCAG 1.4.3, so this is not
  a conformance failure. Forced colours are fine (GrayText border).
- **Why it matters for Iryna:** At 200% she sees a faint word without a
  shape. In dark it looks like a placeholder, not a button.
- **Suggested fix:** Use `--text-2` for the disabled label, which keeps it
  apart from the enabled `--text`. Draw the capsule with a 1px `--separator`
  border (or `--text-3` at 40%) instead of a 60% fill.

### A11Y-9 polish: Deny and Allow keep empty space on the right for a hidden key cap (the owner's "extra spacing on the right buttons")

- **Area:** ui/src/approvals (`Approvals.svelte`, `kbd.off`)
- **Steps:** 1. Look at an approval card that does not have focus.
- **Expected:** The labels are centred in their capsules.
- **Actual:** `kbd.off { visibility: hidden }` keeps the "N" and "Y" caps'
  width (plus the gap), so "Deny" and "Allow" sit left of centre with about
  20 px of empty space on their right (`o3/11-approval.png`). On focus the
  caps appear and the labels look centred (`o9-640/63-640-cardfocus.png`).
- **Why it matters for Iryna:** At 200%, off-centre labels read as a layout
  glitch. The fixed width does avoid a jump on focus.
- **Suggested fix:** Either always show the caps, at the quieter colour
  already defined, or hide them with `display: none` and give both buttons a
  fixed `min-width`, so nothing jumps and nothing is off-centre.

### A11Y-10 minor: Tasks view outline: the headings say "Agents", Approvals is an h2 inside the task, and an empty Approvals region is in every task

- **Area:** ui/src/agents (`AgentsPanel.svelte`); ui/src/approvals; ui/src/shell (main landmark name)
- **Steps:** 1. Open a task in Tasks. 2. List the landmarks and headings
  (NVDA Insert+F7).
- **Expected:** A "Tasks" landmark or heading for the list, the task's title
  as the next level, and the approvals under it.
- **Actual:** The outline is: main "Agents and approvals", H1 Ovra, H2
  Agents, H3 Needs you, H3 Fix the typo (task), **H2 Approvals (1 waiting)**,
  H3 Run ls -la. A finished task still has region "Approvals" with "Nothing
  waits for your approval." and the sr-only key help. The task list is not
  its own region and has no "Tasks" heading. "Agents 1 of 3" is plain text.
- **Why it matters for Iryna:** She jumps by heading level. The H2 inside the
  task sends her "up" out of it, and the empty Approvals region is noise in
  every task.
- **Suggested fix:** In Tasks, name the main landmark "Tasks" and give the
  list `<nav aria-label="Tasks">` or a heading. Render the in-task approvals
  heading as `h4` (or `aria-level`), and do not render the region in a task
  while nothing waits. Label "1 of 3" as "1 of 3 agents running".

### A11Y-11 minor: a "Ready for review" row says "Done", and the title bar counts it as "needs you" (owned by parallel thread: duplicate signals / the word "Review")

- **Area:** ui/src/agents (task rows); ui/src/shell (title bar counter)
- **Steps:** 1. Finish "Checkpoint the notes" in a separate copy. 2. Read the
  row and the title bar.
- **Expected:** One word for the state, the same as the section's.
- **Actual:** The row is under "Ready for review 1" and reads "Checkpoint the
  notes Done Review". It shows the "Ready" glyph (a filled check) with the word
  "Done" and a green "Review" pill. The title bar says "1 needs you" while the
  Needs you section is empty, and "2 needs you" with only one task in Needs
  you (`o8-dark/50-dark-mixed.png`). In forced colours, the Ready and Needs
  you glyphs are both plain white discs, so only the words tell them apart,
  and the words disagree.
- **Why it matters for Iryna:** She relies on the words, not the glyphs.
  Three different words for one state make her open the task to find out.
- **Suggested fix:** Use `STATUS_WORD.ready` ("Ready") or "Ready for review"
  as the row's state word, and count only Needs you rows in the title bar.

### A11Y-12 minor: the done toast covers the composer's Send button, and at 640 px it covers the task header

- **Area:** ui/src/notify (`Notifications.svelte`, `place()`)
- **Steps:** 1. Let a task finish while the Reply box has focus, at 1280,
  1024 and 640 px wide.
- **Expected:** The toast does not cover the focused control's own row
  (WCAG 2.4.11). `place()` already tries to avoid this.
- **Actual:** At 1280x800 the toast (y 708 to 768) covers "Send", leaving
  "end" visible (`o5/32-done.png`). At 1024 it covers the composer's lower
  left. At 640x400 it sits over the "‹ Tasks / Archive" header
  (`o9-640/64-640-done.png`). `place()` checks only the focused element's
  box (the textarea), not its controls row. The toast and its "Review"
  button stay after Keep (owned by parallel thread: buttons after review).
- **Why it matters for Iryna:** At 200% the toast covers the controls she is
  about to use, and its "Review" button points to something already decided.
- **Suggested fix:** In `place()`, test against the focused element's
  `closest(".composer, form, [role=group]")` instead of the element alone.
  Drop the done toast when its review closes.

### A11Y-13 minor: first run: "Check again" loses focus, the start screen has an empty "File tree" heading, and the New project form's order (owned by parallel thread: first run without Claude installed, for Check again)

- **Area:** ui/src/agents/setup (Check again); ui/src/shell (start screen, New project form)
- **Steps:** 1. Start with no project. 2. Press Enter on "Check again". 3.
  List the headings. 4. Press Enter on "New project…", then Tab through the
  form, then press Escape.
- **Expected:** Focus stays on Check again, and the result is announced
  ("Claude is ready"). Only real sections have headings. The form's order is
  Name, In folder, Create, Cancel, and Escape cancels.
- **Actual:** After Check again, `activeElement` is `BODY` and nothing is
  announced. The start screen has H2 "File tree" with nothing under it. In the
  form, the order is Name, Create, Cancel, then "In folder", so she reaches
  Create before she has seen where the project will go. Escape leaves focus in
  the Name field and the form open.
- **Why it matters for Iryna:** These are her first minutes in Ovra.
- **Suggested fix:** Keep the button mounted while checking (use
  `aria-disabled` and "Checking…"), and announce the result in the region's
  `role=status`. Do not render the tree heading without a project. Move "In
  folder" before the buttons. Let Escape act as Cancel and return focus to
  "New project…".

## What worked well

- The approval card is a focusable `group` named by its title ("Run ls -la",
  "Edit README.md"). Its `aria-describedby` reads the task, the No sandbox
  chip and "Y allows, N denies, Shift+N denies with a message". Deny and
  Allow have `aria-keyshortcuts`. Return never allows. An Edit shows its diff
  as real `deletion`/`insertion`.
- Alt+Shift+A and the "1 needs you" button both put focus on the oldest card.
  Pressing Y on the heading for an unread request says "New request: press
  Alt+Shift+A to read it first." After the last answer, focus goes back to the
  Reply box. Shift+N opens "Message to the agent" with focus in it, and
  Ctrl+Enter sends.
- Task completion is announced politely: "Fix the typo in README is done.",
  and "… is done: 1 file changed." The agent's last line is spoken once. The
  Summary is a `region` with a heading and a `dl` (Done, Checked, Left).
- The mode menu is a proper `menu` of `menuitemradio`s with descriptions in
  their names. The task boxes are labelled "Describe a task" and "Reply".
  Discard asks first and focuses Cancel, with a clear sentence about what
  happens.
- All text measured in the new screens has at least 4.5:1 in both themes:
  section heads 5.89:1, "Needs you" 5.90:1, the Approve and Review pills
  5.24:1 and 5.02:1, the No sandbox chip 5.24:1 to 5.88:1, and "Allow" 6.08:1.
  The status glyphs reach 3:1 (Done ring 3.47:1 light, 3.66:1 dark), and each
  sits next to a word.
- Focus rings are a 2px accent outline everywhere tested (5.37:1 light,
  8.45:1 dark). In forced colours, the cards, chips, buttons and glyphs keep
  their outlines.
- With reduced motion, the working spinner and Allow's arming fill do not
  animate.
- Settings is a modal dialog with a labelled search, `aria-current` panes and
  a real `fieldset`/`legend` radio group. Escape returns focus to where it
  was.
