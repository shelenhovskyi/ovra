# Taras (colour vision): Paper round

Build: `main` b1f1e1c, headless, Chromium 158.0.8127.88 (Playwright).
Viewports: 1440x900, 1280x800, 1024x700, 740x700 (list as a drawer), phone
390x844 (touch). Light and dark (`emulateMedia`, 450 ms wait for the fade).
Scope: first screen, Coordinator page with mixed tasks (asks, wants approval,
failed, queued), a task page (steps, parts ask row, question card), the side
(Parts, Changes, Files, Terminal, Activity; part chips, All changes / Last
step), the project Changes diff, the review diff, Needs you menu, toasts,
command palette, project menu, Settings (General, Access, Agents, Extras,
Devices, and Extras > Extensions with one extension on and one off), the
phone app (task list, approval card, Computer). Fixtures: `small` (seeded),
scripted fake agent.

Method: seven scripted walks (scratch, not in the repository). Each state was
shot plain and through SVG `feColorMatrix` filters on `html` (Machado 2009,
severity 1, linear RGB: protanopia, deuteranopia, tritanopia) and
`grayscale(1)`. In the page I logged every status glyph's fill and edge
against its blended background, the computed style of every
`aria-pressed` / `aria-selected` / `aria-checked` / `aria-current` control
(text contrast, fill against its parent, edge, weight), every visible text
node under 4.5:1, and the focus ring of focused controls. Offline I ran
`check.mjs` on `theme.css` and computed CIELAB dE between colour pairs under
each simulation.

## Summary

Taras can do the job in Paper, and much of last round's work holds: the
failed glyph now has a "!", the pressed part chips have a 2 px accent edge,
the state tokens now differ in lightness (greyscale works in the list), and
the phone app gives every task a word and a shape. What costs him most now
is the project diff in the side. Added and removed lines differ only by a
red or green tint: under deuteranopia they are dE 0.7 apart in light, and
there is no bar. Next, a failed task still says "Stopped" with the grey stop
square in Needs you and in "These wait for you". And in light, Paper's
`--sel` fill on `--s0` is 1.03:1, so which side tab is open is told only by
a slightly darker icon. Overall the style reads calm and mostly honest. The
problems are a few places where Paper's soft fills became the only cue.

## Findings

### CVP-1 major: Project diff: added and removed lines differ only by a tint that vanishes under deuteranopia; no bar, and the sign sticks to the code

- **Area:** ui/src/git (`GitDiff.svelte`, `.added` / `.removed` lines
  484-489, the `.sign` span at line 322)
- **Screen / scheme / size:** side > Changes > a changed file (project
  working copy); both schemes; 1440x900.
- **Steps:** 1. Change line 1 of README.md and replace line 3 in the
  project. 2. Open the side, Changes, README.md. 3. View the result through
  the deuteranopia and greyscale filters.
- **Expected:** Added and removed lines differ by something other than hue:
  a full-height bar (solid for added, dashed for removed), as the review
  diff (`PatchView.svelte`) draws, and a sign in a column of its own.
- **Actual:**
  - Line fills: dark removed `#3d292d` vs added `#293733` (luminance 1.09:1,
    dE 17 normal, **2.7 deutan, 4.7 protan**). Light `#f2e7e8` vs `#e4ede9`
    (1.01:1, dE 7.6 normal, **0.7 deutan, 1.7 protan**). They look the same
    under both filters and in greyscale (`cvp1-git-diff-tint-only.png`,
    top: dark plain / deutan / grey, bottom: light).
  - The `.line` has no left border here (computed `border-left: 0`).
  - The "+" / "-" sit right against the code with no gap and in the text
    colour, so a removed line "-A small project" and a context line of
    a Markdown list " - [ ] item" differ by one space of indent.
  - The two number columns (old empty or new empty) are the only other cue.
- **Why it matters for Taras:** He reads diffs before he commits ("Commit 3
  files" is right above). Under his deuteranomaly the red and green tints
  are one beige. Lists, `-` flags and YAML lines make the glued sign
  ambiguous.
- **WCAG:** 1.4.1 Use of Color
- **Suggested fix:** In `GitDiff.svelte` give `.line` the same 3 px left
  bar as `PatchView.svelte`, and use the forced-colours shapes in every
  mode: `.added { border-left: 3px solid var(--ok) }`, `.removed {
  border-left: 3px dashed var(--danger) }`. Give `.sign` a fixed `2ch` width,
  centred, as PatchView does. (Same shape rule for PatchView: still open
  CV-7.)
- **Size:** small fix

### CVP-2 major: A failed task still reads "Stopped" with the grey stop square in Needs you and "These wait for you"

- **Area:** ui/src/needs (`rows.ts`, `wordOf()` lines 21-26: a failed turn
  maps to `"stopped"`), used by `NeedsList.svelte` and the Coordinator's
  waits list (ui/src/coordinator)
- **Screen / scheme / size:** Needs you menu and the Coordinator page; both;
  1024x700 and 1440x900.
- **Steps:** 1. Give the Coordinator "Broken build check" (the fake fails
  with 529). 2. Look at the list, the task header, the phone list, then
  open Needs you and read "These wait for you" on the Coordinator page.
- **Expected:** One word and one glyph for this state everywhere: "Failed"
  with the red "!" ring.
- **Actual:** The list row, the task header and the phone say "Failed" with
  the "!" glyph (fixed since CV-2). But the Needs you menu says
  "Stopped" with the grey square, and the waits list says "Stopped" in
  amber (`cvp2-failed-reads-stopped-in-needs-you.png`, `03-coord-mixed`).
  The square is the shape he learned for "I stopped it myself".
- **Why it matters for Taras:** Needs you is where he triages. A square
  there tells him "I stopped it", so he skips the one task that broke. He
  cannot use the red to correct it.
- **Suggested fix:** In `rows.ts` return `"failed"` for a failed turn (the
  `WORD` / `WORD_GLYPH` entries already exist). Add a unit test that a
  failed need gives the word "Failed" and the glyph `failed`.
- **Size:** small fix

### CVP-3 major: In light, the open side tab and "Task / Project" are told by a fill of 1.03:1; the tabs are icons only

- **Area:** ui/src/side (`Side.svelte` `.seg` rules, lines 750-755) and
  ui/src/shell (`theme.css` `.seg` with `--sel`, light `--sel: #efece7` on
  `--s0: #ebe9e4`)
- **Screen / scheme / size:** the side's tab bar and its "Task / Project"
  switch; light (dark weaker but readable); 1280x800 and 1440x900.
- **Steps:** 1. Open a task with parts, open the side. 2. Switch between
  Parts, Changes, Files in light. 3. View it through the greyscale filter.
- **Expected:** The open tab differs from the others by at least 3:1 in one
  property (fill against track, an edge, or a mark), not by a near-white
  fill.
- **Actual:** Selected tab fill `#efece7` on the track `#ebe9e4`: **1.03:1**
  (dE 1.2, the same under every filter). Dark: `#2b2a27` on `#161514`,
  1.27:1. Weight stays 500 on both. The only other cue is the icon's
  colour, `--text` vs `--text-2`, on a 16 px icon. "Task / Project" is the
  same (1.03:1 in light). See `cvp3-side-tab-selected-1-03.png`: rows 1-2
  dark plain and grey, rows 3-4 light plain and grey. In light, nothing marks
  the Parts tab as open.
- **Why it matters for Taras:** The side shows Parts, Changes and the
  project's Changes in the same frame. He has to know whether he looks at
  this task's changes or the whole project's before he presses Keep or
  Commit.
- **WCAG:** 1.4.11 Non-text Contrast (the state of a control)
- **Suggested fix:** Mark the chosen segment with more than a fill. Either
  (a) in `.seg` give `[aria-selected="true"]` etc. the island white
  `--s1` plus `box-shadow: 0 0 0 1px var(--separator), 0 1px 2px …` (a
  raised chip on the track, which reads on `--s0` in both schemes), or
  (b) an inset `1px var(--text-3)` ring (3.7:1). Then check selected vs
  track at 3:1 in `theme.test.ts`.
- **Size:** small fix

### CVP-4 minor: Other "current" marks are a soft fill alone: list row, Decides, Settings nav, palette row (1.15 to 1.32:1)

- **Area:** ui/src/list (`Row.svelte` 127-129), ui/src/coordinator
  (`Page.svelte` `.chips` 816-819), ui/src/settings (`Settings.svelte`
  546 and 758), ui/src/palette (`Palette.svelte` 361); tokens `--sel`,
  `--sel-focus` in `theme.css`
- **Screen / scheme / size:** all; both; 1440x900.
- **Steps:** 1. Open a task (the list row turns current). 2. Look at
  Decides, "Checks with you / Balanced / On its own". 3. Open Settings, any
  pane. 4. Mod+K, arrow down. Measure each pressed vs unpressed.
- **Expected:** Current or picked differs by at least 3:1 in one property,
  or by a shape or weight, so it holds in greyscale.
- **Actual:** Current row `--sel` on the list: 1.18:1 light, 1.21:1 dark.
  "Balanced": the same fill, weight 500 like the others, text `--text` vs
  `--text-2`. Last round this was a solid pill that read in every filter.
  Settings nav current: 1.15:1 light, 1.20:1 dark, same text colour as the
  other panes. Palette active row `--sel-focus`: 1.17:1 light, 1.32:1 dark.
  The Coordinator item keeps an inset accent ring (good), and the part
  chips now have a 2 px accent edge (CV-1 fixed).
- **Why it matters for Taras:** A fill a few percent darker is the cue he
  loses first. "Balanced" decides how often agents stop to ask him. Here
  the row word (shown only on the current row) and the page title
  partly make up for it, so this is friction, not a block.
- **WCAG:** 1.4.11 Non-text Contrast
- **Suggested fix:** Reuse the one cue that works, the Coordinator item's
  `inset 0 0 0 1px var(--accent)`, or a 3 px `--accent` start bar, for
  `[aria-current="page"]` rows and the Settings nav. Make the Decides
  `[aria-checked="true"]` weight 600 with the same ring (or bring back the
  solid pill). In the palette add the ring only on the active option.
- **Size:** small fix

### CVP-5 minor: Under tritanopia in dark, the warm "waits for you" colour turns into the error pink

- **Area:** ui/src/shell (`theme.css` dark `--warn: #f0ad55`,
  `--danger: #ff6b98`)
- **Screen / scheme / size:** Coordinator page, list, Needs you menu; dark;
  1440x900.
- **Steps:** 1. Have one task asking, one wanting approval, one failed.
  2. View it through the tritanopia filter in dark.
- **Expected:** "Waits for you" and "error" stay apart in hue or lightness
  for every type.
- **Actual:** Greyscale now works (warn L* 75 vs danger L* 65 in dark,
  38.6 vs 29.7 in light: better than last round). But under tritanopia in
  dark both read as salmon or pink (dE 30.7, luminance only 1.38:1).
  "Needs you", "Wants approval", "Asks you" and the needs-you dot look like
  the failed "!" and the "Bypass" chip (`cvp6-tritan-warn-reads-as-danger.png`).
  Accent vs danger in dark has the same lightness (1.06:1). `check.mjs`
  passes, as its dark limit is dE 18.
- **Why it matters for Taras:** For tritan users, everything that waits on
  them looks broken. Words sit beside most of it, so it is friction, but
  the Needs you header and dot are the first thing scanned.
- **Suggested fix:** Pull dark `--danger` down in lightness (about L* 55,
  still 4.5:1 on `--s4`) or shift it toward magenta-red, so warn vs
  danger is at least 1.6:1 in luminance. Raise `check.mjs` /
  `theme.test.ts`'s dark tritan limit for warn vs danger to dE 40.
- **Size:** flow change (a token change seen on every screen; one design
  pass on the dark state colours)

### CVP-6 polish: A toast's level is still a 7 px coloured dot

- **Area:** ui/src/notify (`Notifications.svelte` `.dot`, lines 569-581)
- **Screen / scheme / size:** any toast; both; 1440x900 and 740x700.
- **Steps:** 1. Start "Broken build check". 2. Look at the toast through
  greyscale or deuteranopia.
- **Expected:** Info, attention and error differ by shape too.
- **Actual:** The same 7 px circle in `--accent`, `--warn` or `--danger`.
  The failure toast says "failed" in its text, which carries the meaning
  this time. Still open: part of CV-2.
- **Why it matters for Taras:** Toasts that do not say their level in words
  (attention vs info) are told apart by the dot only.
- **Suggested fix:** Use the glyph shapes: the "!" ring (`failed`) for
  errors, the needs-you dot for attention, no mark for info.
- **Size:** small fix

Still open: CV-7 (the review diff in `PatchView.svelte` draws the added and
removed bars as solid `--ok` / `--danger`, hue only; the dashed bar exists
only in forced colours). Still open: CV-6 (the waits list colours every word
`--waits`, so "Ready for review" is amber there and blue in the list). Fixed:
CV-1 (pressed chips have a 2 px accent edge, 6.9:1 on the side), CV-4 (no
`--text-3` text under 4.5:1 on enabled controls; only disabled
"Start" / "Commit" / "Send" at 3.2:1, which WCAG exempts). Mostly fixed:
CV-2 (see CVP-2 and CVP-6), CV-3 (lightness now differs; see CVP-5). LV-9:
the focus ring on filled accent buttons is still the button's own colour
(1:1), but the 1 px gap of `--s1` makes it show in greyscale (ring 6.9-7.6:1
against the card).

## What worked well

- Status glyphs keep their shapes in every filter, light and dark: "?" dot,
  plain dot, "!" ring for failed (new), outlined check, dashed still ring
  for queued. The needs-you dot in light (`--waits-fill #b86200`) is 4.4:1
  on white and stands apart from the accent ready dot by lightness too.
- The phone app: every row has a word ("Asks you · 1 question", "Wants
  approval", "Failed", "Queued"), and the approval card's Allow / Deny
  differ by a solid fill that reads in greyscale.
- Settings > Extras > Extensions: on and off switches differ by knob side
  as well as fill. The off switch keeps a 1 px `--text-3` edge (3.7:1) in
  light, so it never disappears in greyscale.
- The access levels in Settings > Access each have their own shield icon,
  and the chosen one has a filled radio dot and bold text.
- State colours as text keep contrast on every surface measured: warn
  6.8-9.0:1, danger 6.5-9.5:1, accent 6.9-7.6:1. Focus rings are 6.2-7.6:1
  against what is around them.
- Git status letters (M, U) are letters, so they do not depend on their
  amber or teal colour.
