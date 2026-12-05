# Taras (colour vision): access round

Build: `main` e988bd8, headless, Playwright Chromium (playwright-core 1.63.0),
1440x900, dark and light.
Scope: the Coordinator page, the task list, a task with steps, parts, a
question and a settings card, approvals (Ask first), a failed task, review
(Show changes, part chips, the diff, Mark as read, Keep). Fixtures: `small`
(seeded), scripted fake agent.

Method: eight scripted walks (scratch folder, not in the repository). Each
state was shot plain and through SVG `feColorMatrix` filters on `html`
(Machado 2009 at full severity for protanopia, deuteranopia and tritanopia,
in linear RGB, plus full greyscale). I logged every status glyph's computed
colours, the computed style of every `aria-pressed` / `aria-selected`
control, and the contrast of every visible coloured text node against its
real (blended) background. The theme tokens were also simulated offline:
the colour distance (CIELAB dE) between `--accent`, `--warn`, `--ok`,
`--danger` and `--text-3` under each filter.

## Summary

Taras can do the whole job: the status glyphs mostly differ by shape (a "?"
dot, a plain dot, a filled check, an outlined check, a square, a spinning
ring), the diff has "+" and "-" signs, and "Mark as read" turns into
"Read" with a check. Three places still lean on hue alone, and they cost
him the most. Which part's changes he is looking at is shown only by accent
colour, and in greyscale the chosen part looks dimmer than the others. A
task that failed looks the same as one he stopped himself. And the four
state colours have the same lightness, so in greyscale they become one grey,
and under tritanopia "needs you" amber turns into error red.

## Findings

### CV-1 major: The chosen part, and every other pressed toggle, is told by hue only; in greyscale it looks less chosen than the rest

- **Area:** ui/src/kit (`buttons.css`, `:is(.btn, #kit)[aria-pressed="true"]`,
  lines 80-84), used by ui/src/side (`Side.svelte` part chips) and
  ui/src/review
- **Steps:** 1. Start "Plan and add Sign in with Apple". 2. Open the task,
  open the side, Parts tab. 3. Look at the chips "apple-button" and
  "apple-server". 4. Repeat in light, and through the greyscale and
  deuteranopia filters.
- **Expected:** The pressed chip differs from the others by something that
  is not hue: a heavier border, a check, bold text, or a fill with a clear
  lightness step.
- **Actual:** Pressed = accent text on `--accent-soft` with a transparent
  border. Not pressed = body text on a grey fill with a 1 px border. In
  greyscale the pressed chip loses its border and its text turns _darker
  grey in dark_ (accent L 0.45 against text L 0.79, 1.7:1 between them), so
  the chosen part reads as the disabled one. In light both texts are dark
  and the two fills differ by under 2 % lightness
  (`cv1-pressed-chip-hue-only.png`: rows 1-3 dark plain, grey, deut; rows
  4-6 light). The same rule marks "All changes / Last step" and the part
  chips in the side's command list.
- **Why it matters for Taras:** He reviews one part at a time and presses
  Keep on what he sees. If he cannot tell which part is shown, he can keep
  the part he has not read.
- **WCAG:** 1.4.1 Use of Color; 1.4.11 Non-text Contrast
- **Suggested fix:** In `buttons.css` give the pressed state a non-hue cue
  that holds in greyscale: keep a 1 px border in `--accent` (or
  `currentColor`) and a semibold weight, or the same filled look the
  Decides radiogroup uses ("Balanced" is a solid pill and reads fine in
  every filter). Check that pressed vs not pressed differ by at least 3:1 in
  one property (border against background, or fill against fill).
- **Size:** small fix

### CV-2 major: A task that failed looks like one he stopped himself; "failed" is only a 7 px red dot in a toast

- **Area:** ui/src/kit (`status.ts`, `word()`: a non-check failure maps to
  "stopped"), ui/src/list (`Row.svelte`), ui/src/notify
  (`Notifications.svelte` `.dot`, lines 555-567)
- **Steps:** 1. Start "Broken build check" (the fake fails with a 529).
  2. Look at the list, the Coordinator page and the task header.
- **Expected:** One look at the list tells him which task failed: a word or
  a glyph of its own ("Failed", the red-ringed failed glyph with an "!" or
  a cross), the same in the list, the waits list and the header.
- **Actual:** The list shows the grey square of "Stopped", the waits list
  says "Stopped" in amber, the header says "Stopped" with the grey square
  (`cv2-failed-shows-as-stopped.png`). The only place that says "failed" is
  the toast, whose level is a 7 px dot (accent / amber / red: same shape for
  info, attention and error) and which goes away. The task body says "Your
  last turn failed" in grey text. The kit has a `failed` glyph (red ring)
  but it is used only for a failed check.
- **Why it matters for Taras:** "Which failed" is one of the four things he
  scans for. A stop square means "I did that", so he skips the task. The red
  toast dot is the one cue he cannot see.
- **Suggested fix:** (a) Give a failed turn its own word and glyph: "Failed"
  with the `failed` glyph, and add a mark inside it (a cross or "!") so it
  differs from "Kept/No changes" by shape, not only by its red ring.
  (b) If "Stopped" stays the word by design, at least use a distinct glyph
  for "stopped because it failed" and give toast levels a shape (an icon
  per level instead of a coloured dot).
- **Size:** flow change

### CV-3 minor: The four state colours have the same lightness; in greyscale they are one grey, and under tritanopia "needs you" amber becomes error red

- **Area:** ui/src/shell (`theme.css`, `--accent`, `--warn`, `--ok`,
  `--danger`, lines 26-34 and 76-84)
- **Steps:** 1. Open the Coordinator page with one task asking, one ready
  and one failed. 2. View it through the greyscale and tritanopia filters.
- **Expected:** Where colour adds meaning (attention vs error vs good news),
  the colours also differ in lightness, so the meaning survives greyscale
  and every type of colour blindness.
- **Actual:** Simulated dE between tokens:
  - greyscale, light: accent, warn, ok and danger are dE 0-1 apart (all
    5.6-5.9:1 on `--s1`); dark: dE 1-11.
  - tritanopia, dark: warn turns pink (dE 32 from danger); "Needs you",
    "Asks you", the "?" glyph and "Ready for review" in the waits list all
    read as error red (`cv4-tritan-warn-reads-as-error.png`). Accent vs ok:
    dE 13 (dark), 8 (light).
  - deuteranopia, light: warn vs danger dE 9; protanopia, light: ok vs
    danger dE 11.
    Where words sit beside the colour this is only friction. Where they do
    not, the colour carries the meaning alone: the toast's level dot (CV-2),
    the access chip's severity ("Full access" amber vs "Bypass" red), the
    settings card's risk line (CV-5).
- **Why it matters for Taras:** He reads the amber "Needs you" as "broken"
  under tritanopia, and in greyscale the colour code tells him nothing.
- **Suggested fix:** Separate lightness by role instead of hue only: for
  example in dark keep `--warn` light (L 0.49) and drop `--danger` darker
  but still 4.5:1 (about L 0.25), so warn vs danger differ by at least
  1.5:1 in luminance; mirror it in light. Then any place that still uses a
  colour as its only cue (toast dot, access chip) gets a shape (CV-2, CV-5).
- **Size:** flow change (token change touches every screen; needs a design
  pass)

### CV-4 minor: The step count "3/4" in a row is 2.96:1 to 3.66:1

- **Area:** ui/src/list (`Row.svelte` `.steps`, line 115: `color:
  var(--text-3)`)
- **Steps:** 1. Start "Plan and add Sign in with Apple". 2. Look at its row,
  unselected and selected, in dark and light.
- **Expected:** At least 4.5:1 for 14 px text.
- **Actual:** "3/4" in `--text-3`: 3.66:1 unselected and 2.96:1 selected in
  dark, 3.47:1 and 3.05:1 in light (measured against the blended row fill).
- **Why it matters for Taras:** Low-contrast grey on a tinted fill is the
  first thing he loses; the count is how he tells how far a task is.
- **WCAG:** 1.4.3 Contrast (Minimum)
- **Suggested fix:** Use `--text-2` for `.steps` (6.9:1 dark, 5.9:1 light).
- **Size:** small fix

### CV-5 minor: A settings card's risk is told by red text; under deuteranopia it is the same khaki as "Needs you"

- **Area:** ui/src/requests (`SettingsRequest.svelte`, `.risk`, lines
  117-120)
- **Steps:** 1. In the Plan task, wait for the card "Network: allow
  appleid.apple.com". 2. View it through the deuteranopia filter.
- **Expected:** A change that loosens security says so with a mark or word
  as well as colour, so it stands apart from the card's amber numbers and
  the "Asks you" words around it.
- **Actual:** The change line and its risk sentence turn red (6.5:1, fine
  for contrast). Under deuteranopia red becomes the same khaki as the amber
  "1" and "2" badges and the "Asks you" words on the same screen
  (`cv6-deut-risk-line-same-as-amber.png`). The risk sentence helps, but
  nothing at a glance says "this one loosens security".
- **Why it matters for Taras:** Apply is the filled primary button right
  under it; the warning has to stop him before the button does.
- **Suggested fix:** Put the warning icon (the triangle from "No sandbox on
  this computer") before a risky change line, or start the risk sentence
  with "Loosens security:". Keep the red.
- **Size:** small fix

### CV-6 minor: One state, two colours: "Ready for review" is blue in the list and amber in "These wait for you"

- **Area:** ui/src/coordinator (`WaitRow.svelte` uses `--waits`, which is
  `--warn`), ui/src/list (`Row.svelte` `.ready .state` uses `--accent`)
- **Steps:** 1. Let "Fix the typo in the README" become ready for review.
  2. Compare its row word, its glyph, and its line under "These wait for
  you".
- **Expected:** A state keeps one colour everywhere, so a colour he can tell
  apart can be learned.
- **Actual:** Row: blue word and blue filled check. Waits list: amber
  "Ready for review". "Stopped" is amber in the waits list and grey in the
  header (`10-coord`, `20-mixed`).
- **Why it matters for Taras:** He builds his own colour code from what he
  can still tell apart (blue vs yellow works for him). Two colours for one
  state break it.
- **Suggested fix:** In the waits list colour the word by its state (the
  same mapping as `Row.svelte`), or make all waits-list words `--text-2`
  and let the glyph carry state.
- **Size:** small fix

### CV-7 polish: Added and removed diff lines differ by hue only, apart from the sign

- **Area:** ui/src/viewers (`PatchView.svelte` `.added` / `.removed`,
  lines 330-337)
- **Steps:** 1. Open any review diff. 2. Compare the 3 px left bar and the
  tint of added and removed lines through the deuteranopia filter.
- **Expected:** The full-height cue differs by shape as well, as it already
  does in forced colours (solid vs dashed bar).
- **Actual:** "+" and "-" are drawn (good). The bar and tint are `--ok` vs
  `--danger`, dE 12 apart under deuteranopia in dark, dE 11 under
  protanopia in light. The fake agent only adds lines, so I checked removed
  lines from the code and the tokens, not on screen.
- **Why it matters for Taras:** On a long diff he scans the bar, not the
  1-character sign.
- **Suggested fix:** Use the forced-colours rule in every mode: solid bar
  for added, dashed for removed.
- **Size:** small fix

Still open: LV-9 (the focus ring on filled accent buttons such as Keep
changes is the same accent as the button; in greyscale it is a thin grey
line around a grey pill). Still open: ADHD-6 (row words show only on the
selected row, so in the list the glyph is the only cue; the shapes hold in
every filter I tried, `cv-list-glyphs-grey.png`, except failed vs stopped,
CV-2). Still open: LV-8 (two accent rings on screen).

Outside this persona, seen in passing: the failed task's body shows the
raw wrapper text `<untrusted origin="failure">API Error: 529
Overloaded</untrusted>` (`22-broken`).

## What worked well

- Status glyphs are built on shape first: "?" on a question, a plain dot on
  an approval, a filled check for ready, an outlined check for done, a
  square for stopped, a solid or dashed ring for working or queued. In
  greyscale and in all three simulations each one stays apart from the
  others.
- The diff shows "+" and "-" signs and line numbers; the summary says
  "+1 -0" in signs, not just colour.
- "Mark as read" becomes "Read" with a check, a word and an icon change.
- The Decides control and the access menu mark the choice with a filled
  pill or a filled radio dot, which reads the same in every filter.
- Coloured text keeps contrast on every surface I measured: warn 5.2-9.2:1,
  danger 5.8-6.5:1, accent 5.1-8.8:1, primary buttons 6.7-8.8:1.
- The side's Parts tab marks "a part waits" with a dot that is there or
  not there (and a hidden phrase), not a colour change.
