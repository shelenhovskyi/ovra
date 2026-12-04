# Design-lead critique: APPLE and GOOGLE (2026-12-03)

Material: the 51 dark screenshots of the fake-agent walk (1440x900, 38 at 1024x720) and light 01, 02, 05, 08,
13, 19, 27, 33, 39, 41. Where a finding names a rule, the rule is from `docs/glossary.md` or
`ui/src/kit/buttons.css`. Contrast numbers come from pixels sampled in the PNGs (WCAG formula). They are
approximate because of anti-aliasing.

## Apple - verdict

The bones are right: a calm three-island layout, capsule controls, one centred reading column and a real decision bar.
But the chrome does not recede. Amber status words, repeated labels and waiting times shout over the content, and the type scale is inverted: page titles are 14px while markdown H1s inside panels are about 28px.
Pages that are not the task view (Activity log, Skills, This week, Earlier tasks) use a different grid. Several controls look like plain text, which costs clarity when a person makes a decision.

### APL-1 The list is a wall of amber; colour no longer means "look here"

- Screens: 05, 07, 08, 10, 17, 18 (light 05, 08)
- Problem: With five waiting tasks the side list shows the "Needs you" heading, five amber dots and five amber "Wants approval" / "Asks you" words. The Coordinator thread repeats two more amber "Wants approval" labels, and the header adds an amber "Wants approval · waiting under 1 min In your folder". When everything is tinted, nothing stands out, and the titles ("Fix the typo in ...", "Questions about Te...") are cut to make room for the coloured words. In light, the dots become solid brown 14px discs that look heavy (light 05).
- Fix: small. Colour only the glyph. Draw the status word in secondary text (`--text-2`), or drop it in rows whose section heading already says "Needs you" (glossary: "a row does not repeat its section's word"). This gives each title about 90px back. In light, draw the needs-you glyph as a ring or a smaller 8px dot, not a filled brown disc.
- Severity: high

### APL-2 The same fact is said three or four times on one screen

- Screens: 08, 11, 12, 13, 17, 27
- Problem: On 08, "Wants approval" appears in the row, the header and the Needs you count, and the amber card title says "Wants to run a command". "In your folder" is in the header and again as "in your folder shop-app" on the card. On 12, "1 file changed." sits above the bar, "Edited 1 file, used 1 tool +1 −0" is in the thread, and there is a "1" badge on the side toggle. The header's "waiting under 1 min" breaks the owner's rule outright: "A screen does not show ... a wait shorter than an hour".
- Fix: small. In `ui/src/task/header.ts`, drop the time when it is under an hour. While a request card is on screen, hide the header's status line (the card is the status). Drop "1 file changed." from the decision bar when the thread's step line already gives the count.
- Severity: high

### APL-3 Inverted type hierarchy: panel content is louder than the page title

- Screens: 26, 33, 34, 35, 37, 28
- Problem: The page titles "Activity log", "Skills and tools", "This week" and "Earlier tasks" are about 14px semibold. Below them, rendered markdown shows "Rules", "Release steps" and "Shop app" at about 28px bold. The eye lands on file content before it knows which page it is on. The task title (14px) is also the same size as body text, so the header line under it barely reads as a header.
- Fix: small. Use one scale: page title 17/600, section 14/600, body 14/400, meta 12. In the skills detail and the side file viewer, scale rendered markdown down (h1 17, h2 15) so a document never outranks the window title.
- Severity: medium

### APL-4 Words that are buttons but look like text, at the moment of a decision

- Screens: 08, 11, 18, 01, 23, 32, 33, 24
- Problem: On the request card, "Deny and explain..." (top right, grey text) and "Always allow exactly this command in this project" (bottom left, grey text) are controls. They look the same as "The agent says: List files", which is not one. The kit says "plain text is never a button" (`buttons.css`), yet "Type a path instead" (01), Simulator "Start", "Home" and "Stop" (23, 32), "Save as..." (33) and "Open the activity log >" (24) are bare words too. A person deciding about a command cannot see that there are four answers, not two.
- Fix: small. Make all of them `btn quiet` capsules (no fill until hover). Put "Always allow..." and "Deny and explain..." in one row with Deny and Allow, ordered by risk, so all four answers line up as answers.
- Severity: high

### APL-5 Two grids: the task view is centred, every other page is left and full width

- Screens: 08, 28, 33, 34, 35, 37
- Problem: Task and Coordinator pages use a centred column of about 768px (x 484 to 1252) with the title at x 484. Earlier tasks, Activity log, Skills and This week put the title at x 320 and run edge to edge, so the search field in 28 is 1100px wide. In 35 the content stops at x 1056 while "Week / Month" floats at x 1400, and in 34 the filters sit at the far right, away from the title they filter. Each page feels like another app.
- Fix: small. Use one page template: the same max width and left edge as the task column, the title row holding its own controls (segmented control and Close), and content below it in that same width. Tables such as the activity log may go wider, but the title and controls stay on the column's grid.
- Severity: medium

### APL-6 More than one primary action, and two bottom bars

- Screens: 22, 27, 14, 02
- Problem: On 22 two filled accent buttons compete: "Set up a dev server" in the side and "Allow once" on the card. On 27 the decision bar (Discard, "...", Ask for changes, Show changes, Keep all 3) sits directly over the composer (input, settings icon, @, send): two stacked control bars, eight targets. The composer itself comes in two different shapes: the tall Coordinator box with a mode chip and "Start" (02), and the one-line task capsule with three icons (14).
- Fix: flow.
  A) While a decision waits, the decision bar replaces the composer. A quiet "Reply" capsule in the bar brings the composer back, and empty-state buttons in the side are secondary, never primary.
  B) Keep both bars but merge them into one surface: the composer with the decision buttons on its right, where Send would be.
  Recommend A. It gives one primary per view, and the composer is not needed while the person is deciding.
- Severity: medium

### APL-7 The split task's summary line is unreadable and contradicts the button

- Screens: 27, 32, 38
- Problem: Under "Three workers are on it." sits one grey run-on line behind a tiny solid "▸": "3 parts changed NOTES.md. You can keep one version · Part docs asked for review and ended its turn · You kept docs · Parts tests and lint asked ...". It says "keep one version" while the primary button says "Keep all 3", and it shows "You kept docs" while docs reads "Ready" in the list. At the decision point the text and the action disagree.
- Fix: small. Split it into one line per event, or keep only the newest. Make the conflict ("3 parts changed NOTES.md") a sentence in the decision bar, above the buttons. When only one version can be kept, the primary becomes "Keep one..." instead of "Keep all 3".
- Severity: high

### APL-8 The Coordinator's empty page says "Coordinator" four times and opens with two alarms

- Screens: 02, 03, 05 (light 02)
- Problem: The selected row, the page title, the message author and the mode chip all read "Coordinator", and two stacked banners ("No sandbox on this computer." with Check setup, and "This project's own Claude settings are off until you trust them." with Check and trust...) come before the first line of content. Each banner has its own icon and colour (a yellow triangle and an orange shield). The first view of a new project is mostly warnings and labels.
- Fix: small. Drop the author label on the Coordinator's own greeting. Make the mode chip show the mode only when it is not the default (the glossary rule "show what differs from the default"). Merge the two banners into one quiet line: "No sandbox · Project settings off" with one "Check..." capsule that opens Setup check.
- Severity: medium

### APL-9 The side panel opens with three rows of chrome, and some labels repeat

- Screens: 13, 19, 25, 26
- Problem: The side has an icon tab row, then a "Task / Project" segmented control on its own row, then in Files a "Files / Search" segmented control and a "Files" heading. The word "Files" appears three times (26), and a "Terminal" bar sits at the bottom although Terminal is also a tab. In 13 the summary text ("Wrote NOTES.md.") starts at x 1016 while the file header "NOTES.md" starts at x 1000, so two left edges are 16px apart.
- Fix: small. Put Task / Project on the tab row (right side), drop the "Files" heading under the Files / Search control, drop the bottom Terminal bar when the tab exists, and align all side content to one 16px inset.
- Severity: medium

### APL-10 Settings rows do not follow one pattern

- Screens: 39, 41, 47, 50, 43, 48
- Problem: Switches sit on the right in General, Extras and Editor but on the left in Access > "Without a sandbox" (41). "Indent with spaces" (47) and "Let my phones connect over this Wi-Fi" (50) are square checkboxes among switches. "Light or dark — Follows your system" shows a value with no chevron or menu affordance (39). Keyboard (48) is the only pane whose rows are not in an inset card. On macOS, System Settings uses one row pattern everywhere: label left, control right.
- Fix: small. Every boolean is a switch on the right. Every choice is a pop-up capsule with a chevron on the right. Explanatory text goes under the label in 12px. Keyboard rows go in the same card.
- Severity: medium

### APL-11 At 1024 px the top bar and status words are cut

- Screens: 38
- Problem: The branch label shrinks to an icon and "n", the project to "shop-a...", and status words are cut ("Ready for revi...", "Write the ..."). The list keeps 264px of a 1024px window. A status that is cut mid-word stops being a status.
- Fix: small. Below 1100px, hide the branch label (it stays in the project menu), never cut a status word (drop to the glyph alone with the word in a tooltip), and narrow the list to 220px.
- Severity: medium

### APL-12 The first run is a tall empty plate

- Screens: 01 (light 01)
- Problem: The welcome card is a panel from y 68 to y 880, but its content ends at y 597, so a third of the plate is empty. "Type a path instead" floats 46px below the button row. The focused "Choose folder..." has a double ring (a fill plus an outer ring) that looks heavier than the title. The done step's check glyph is grey and the current step's "2" is accent, so the finished step reads as disabled.
- Fix: small. Size the plate to its content and centre it vertically. Put "Type a path instead" in the button row as a quiet capsule. Show the focus ring only for keyboard focus (`:focus-visible`). Draw the done step's check in the accent or success colour.
- Severity: low

## Google - verdict

The surfaces are well layered (canvas, island, card), and text contrast mostly passes AA. But colour roles are not defined: one amber means "warning", "needs you", "ready" and "your folder".
States are inconsistent. Two selected styles, programmatic focus rings on headings, and translucent menus show what lies beneath them. Elevation is broken where it matters most: a toast sits above the Settings modal and the palette.
The same object (a diff, a "no sandbox" warning, an empty state, a disclosure) has three or four different components. That is the opposite of a system.

### GOO-1 Colour roles: one amber for four meanings, and "Ready" splits glyph and word

- Screens: 12, 17, 19 (light 19), 33, 05
- Problem: Amber is used for actions that need the person ("Wants approval"), for a finished state ("Ready", "Ready for review": blue check glyph, amber word), for a location ("In your folder", amber in the 19 header on a task that says "No changes"), and for log rows ("Agent started without a sandbox", 5 times on 33). A colour role has to mean one thing. Here the glyph and the word of a single status even use two roles.
- Fix: small. Define roles in tokens: `--warn` only for what blocks progress (Wants approval, Asks you, no sandbox at a decision); ready = accent for both glyph and word; location and meta = on-surface-variant. Log rows that repeat a fact use the neutral icon colour, and the fact is shown once per task.
- Severity: high

### GOO-2 A toast floats above the modal scrim and the palette, with a count that contradicts the title bar

- Screens: 29, 36, 39 to 50 (dark)
- Problem: "• 1 approval waits Show" is drawn above the Settings scrim and above the palette's scrim, undimmed, at the top of the z-order, so the least important layer is the brightest. It also says "1" while the title bar says "Needs you · 6", and the glossary makes the title bar's count the only count. "approval" is also a word the board does not use.
- Fix: small. While a modal or the palette is open, hide toasts or put them under the scrim, and show them when the layer closes. Drop the number from the toast, or reuse the title bar's count and word: "Needs you · Show".
- Severity: high

### GOO-3 Focus rings appear on headings and two accent outlines show at once

- Screens: 33, 34, 35, 02, 01
- Problem: Opening Activity log, Skills and tools or This week moves focus to the page title, which draws a sharp rectangular 2px accent box around "Activity log", even after a mouse click. That box is the only square-cornered outline in a capsule UI. On 02 the selected Coordinator row and the focused composer both carry a 1px accent outline, so two elements look "active". Focus should be shown for keyboard users and should look the same everywhere.
- Fix: small. Give headings that take focus programmatically `outline: none` on `:focus:not(:focus-visible)`, and when a ring is drawn use the kit's ring radius. Mark the selected row with a fill, not an outline, so the accent outline means only focus.
- Severity: medium

### GOO-4 Two selected states for rows in one list

- Screens: 02, 05, 08, 13 (light 08, 13)
- Problem: When selected, the Coordinator row is an outlined accent card (02, 05). A selected task row has a grey fill and a 3px accent bar on the left (08). In light, the Coordinator card is a white raised surface even when it is not selected (08 light), so it looks selected next to the real selection.
- Fix: small. Use one selected treatment (fill plus left bar) for the Coordinator and task rows, and give the Coordinator the same resting surface as other rows.
- Severity: medium

### GOO-5 Menus show what lies under them and are not anchored

- Screens: 31, 09, 15
- Problem: The row context menu (31) is translucent: "Wants approval" and "Ready for review" show through behind "Open" and "Stop". It also opens over the row it belongs to, covering that row's own status. The task "..." menu (09) covers the side-panel toggle next to it. Menus are the highest temporary surface and must be opaque.
- Fix: small. Give menus an opaque `surface-container-high` with a shadow, and open them at the pointer (context menu) or under the trigger with a 4px gap, never covering the row they act on.
- Severity: medium

### GOO-6 One diff, two renderers in the same panel

- Screens: 13, 14, 16
- Problem: Before Keep, the side shows the added line as a rounded capsule. A stray green "(" sits at its left edge, and the line number "1" sits about 6px above the text baseline. After Keep, the same file is a square unified diff with a "new" chip, an "@@ -0,0 +1 @@" header and a gutter. The person sees the same change look different after acting on it.
- Fix: small. Use one diff component (the 14 one) in both summary and full modes, and fold the hunk header in summary mode instead of switching renderers.
- Severity: medium

### GOO-7 "No sandbox" has four looks and two severities

- Screens: 02, 08, 36, 41, 49
- Problem: The same fact appears as a banner with a yellow triangle and a button (02), a plain grey sentence on the request card (08), a brown-tinted pill with no icon (36, "No sandbox: the agent can change anything you can."), a grey footnote (41), and a red error row with a red X (49, "No sandbox: agents can change anything you can"). Its colour role moves between warning, neutral and error, so a person cannot tell how serious it is.
- Fix: small. Use one inline-notice component (icon, one sentence, optional action) in the warning role everywhere. Setup check uses the same amber icon, because Ovra still runs. Keep red for things that stop work.
- Severity: medium

### GOO-8 Small text under AA in the activity log, and a switch track that barely shows

- Screens: 33 (light 33), 44, 47
- Problem: The agent column in the activity log ("lint", "tests", "Coordinator", 12px) measures about 3.7:1 in dark and 3.5:1 in light, under the 4.5:1 that small text needs. An off switch's track is about 1.2:1 against its card. Only its outline (about 3.2:1) shows the control, so a column of off switches (44) reads as faint rings. The on switch (47) puts a near-black knob on teal, the reverse of the usual "on" handle.
- Fix: small. Use `--text-2` (about 7:1, already used for helper text) for the log's agent column. Give the off track a filled `surface-variant` that reaches 3:1 against the card, and make the on knob the on-primary colour (light).
- Severity: medium

### GOO-9 Control heights and target sizes vary inside one card

- Screens: 43, 49, 41, 12, 27
- Problem: In Settings > Agents, "Check again" and "Set path..." are 28px capsules beside 34px selects and number fields in the same card. The access radios (41) are about 12px dots, with an icon between the radio and its label, so the dot is a small target. The side-toggle badge ("1", "3") is clipped by the toggle's circle at the top right (12, 27).
- Fix: small. Make every control in a settings card 34px tall. Make the whole access row (radio, icon, label, sentence) the click target and drop the icon or move it after the label. Draw the badge inside the circle's bounds, or as a dot.
- Severity: low

### GOO-10 Side tabs change width when selected, so every icon moves

- Screens: 19, 20, 21, 22, 23, 24, 32
- Problem: Only the active side tab shows its label ("Changes", "Files", "Terminal"...), so selecting a tab widens it and pushes every icon to its right by 50 to 70px. The icon you aimed for is no longer under the pointer. The Changes count also shows as "Changes 1" in 13 but as a bare "3" next to the icon in 32. On 24 the task header's side toggle is missing while 19 to 23 show it.
- Fix: flow.
  A) Icon-only tabs of a fixed 34px width, with the name in a tooltip and an `aria-label`. The active tab gets a fill.
  B) Labelled tabs always, and Simulator and Preview move into an overflow when narrow.
  Recommend A. It keeps the side calm and the targets fixed. Also keep the header's side toggle on every tab.
- Severity: medium

### GOO-11 Empty and loading states differ for every tab and page

- Screens: 19, 20, 22, 23, 24, 28, 32
- Problem: The empty states use a different component in each place. Changes shows a sentence at x 1004 ("No changes to review."). Files shows another sentence ("This task has not changed any files yet.") plus an unlabelled file icon on its own row. Preview shows a bold title and a primary button. Simulator shows a list row with a bare "Start". Activity shows a sentence and a chevron link. Earlier tasks shows a sentence under a full-width search. A starting simulator (32) is a blank grey rectangle with no progress indicator, so it looks broken rather than loading.
- Fix: small. Use one empty-state component (one sentence in secondary text at the panel inset, an optional secondary capsule). Use one loading state (an indeterminate bar or a "Starting iPhone 16..." line inside the device frame) wherever content is on its way.
- Severity: medium

### GOO-12 Disclosure controls: three glyphs for one behaviour

- Screens: 13, 18, 27, 36, 33
- Problem: "Edited 1 file" and "Used 3 tools" open with a chevron (">" turning to "v"). The split task's note line opens with a small solid "▸" (27). Settings > Servers "Details" uses the browser's default "▶" (36). In each case the expanded state is drawn differently, so the person learns three controls for one action.
- Fix: small. Use the chevron disclosure from the step rows everywhere, including the `<details>` in Settings: style its `summary` marker away and draw the kit chevron with a 120ms rotation.
- Severity: low

## Assumptions and notes

- "Allow once" is visible on every request card (07, 08, 10, 11, 18), while the glossary lists `Allow once` as a retired word ("Allow / Deny"). `ui/src/approvals/box.ts` returns it on purpose. Either the glossary row or the button is out of date, and the words test does not open a request card. This is not counted above, because the owner has to decide which one is correct.
- The fake agent's "Notes from a worker." and "Three workers are on it." are fixture text, not UI words.
- The missing side toggle on 24 may be a timing artefact of the capture. It is listed under GOO-10 as seen.
