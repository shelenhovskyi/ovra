# Halyna (low vision, 200% zoom): Paper style round

Build: `main` b1f1e1c, headless, Playwright Chromium (playwright-core 1.63.0).
Window sizes: 1440x900, 1280x800, 1024x700, 760x700 (list as a drawer),
640x400 (a 1280x800 window at 200%), 320x256 (400%). Light and dark, each
also with `prefers-contrast: more`; one pass in `forced-colors: active`.
Phone app (`mobile.html`, fake listener as in `phone-app.spec.ts`) at
390x844, at 260x563 (390 at 150%) and at 390x844 with a 24 px root font
(the large-system-font route).
Scope: start screen, Coordinator page with a conversation and a waiting
question, task page while it works (steps, parts, question card), review
(decision bar, part chips, diff), side panel (Changes, Files, Terminal,
Activity), the task More menu, the access menu, the command palette, Needs
you, Settings (all five group pages and Extras > Extensions), the phone task
page with an approval. Fixtures: `small` (seeded), scripted fake agent
("Plan and add Sign in with Apple", "Fix the typo in the readme").

Method: nine scripted walks (scratch folder, not in the repository). Each
screen was measured in the page: the contrast of every visible text node
against its blended background, the edge of every control (the best of its
fill, its border or a 1 px ring against what is behind it), the stroke of
every visible icon, the fill of chosen tabs, segments and rows against
their track, and the computed focus outline. Ratios are WCAG relative
luminance; token maths checked against `theme.css` by hand.

## Summary

Halyna can do the job in Paper: every text she must read passes 4.5:1 in
both schemes, icons are 3:1 or more, focus rings are a 2 px accent at
6.9:1 to 7.6:1, and the 200% layout now scrolls and reflows (LV-1 and LV-2
of the access round are fixed). What Paper takes from her is edges and
"which one is chosen": the chosen side tab is a fill 1.03:1 against its
track, the current Settings page 1.15:1, text fields and secondary buttons
end at a 1.15 to 1.28:1 hairline, and white popovers lie on white islands
at 1.19:1. Her night setting, `prefers-contrast: more`, lifts the control
hairlines but leaves the islands, cards, popovers and every chosen fill
exactly as they were, and the phone app ignores a larger system font for
everything except its captions.

## Findings

### LVP-1 major: The chosen tab, segment, Settings page and Decides level are told by a fill she cannot see (1.03:1 to 1.21:1)

- **Area:** ui/src/side (`Side.svelte` lines 745-750, `.seg` chosen tab =
  `--sel`), ui/src/shell (`theme.css` `.seg > [aria-…="true"]` rule and
  the `--sel` token), ui/src/settings (`Settings.svelte` lines 758-763,
  `.window nav button[aria-current="page"]`), ui/src/coordinator (Decides
  chips).
- **Scheme / size:** both; every size. Worst in light.
- **Steps:** 1. At 1440x900 light, start "Fix the typo in the readme",
  open it and press Show changes. 2. Look at the side's icon tabs and at
  "Task / Project". 3. Open Settings (Ctrl+,) > Extras. 4. Switch to dark
  and to `prefers-contrast: more`.
- **Expected:** The open tab, the chosen segment and the current Settings
  page stand out by more than a tint: an edge, an accent or a weight change
  of 3:1 or more, as the part chips ("docs 1") already do with an accent
  ring.
- **Actual:** Measured fills of the chosen item against its track or
  pane:
  - Side tabs (icon only) and "Task / Project": `--sel` #efece7 on the
    `--s0` track #ebe9e4 = **1.03:1** light; #2b2a27 on #161514 = 1.27:1
    dark. Same font weight (500) as the others; the only other cue is the
    icon colour, `--text` vs `--text-2`, both dark grey in light
    (`lvp1-side-tab-chosen-1.03-light.png`).
  - Settings, current page ("Extras"): `--s3` on white = **1.15:1** light,
    1.20:1 dark, weight 400 like the others, icon `--text` like the others.
    `Settings.svelte` line 546 gives it weight 600 and `--accent-soft`,
    but the `.window` rule at line 758 takes both back
    (`lvp1-lvp2-settings-nav-and-fields-light.png`).
  - Decides "Balanced" (checked) vs "Checks with you": 1.18:1 light,
    1.21:1 dark.
  - `prefers-contrast: more` changes none of these numbers (`--sel` and
    `--s3` are not in the increased-contrast blocks).
- **Why it matters for Halyna:** At 200% she sees one region at a time
  and needs to know which tab she is in before she reads it. The side tabs
  are icons only, so the fill is the only "you are here". She opens
  Activity thinking she is on Changes, or changes a setting on the wrong
  page.
- **WCAG:** 1.4.11 Non-text Contrast (the state of a control), 1.4.1 Use of
  Color (icon colour is the only other cue)
- **Suggested fix:** One "chosen" look for tabs, segments and nav rows, the
  one the part chips already have: an inset 1 px ring in `--accent` (7.6:1
  light, 6.9:1 dark) or in `--text-2` (5.9:1 on the `--s0` track), plus the
  icon in `--accent`. In `Settings.svelte` drop the `.window` override at
  lines 758-763 so the 600 weight and accent icon of line 546 apply. Add a
  unit check in `theme.test.ts` that the chosen look reaches 3:1 against
  its track.
- **Size:** small fix

### LVP-2 major: Text fields and secondary buttons end at a 1.15 to 1.28:1 edge; the palette's field has none (1.02:1)

- **Area:** ui/src/kit (`buttons.css`, `.btn` `background: var(--s3);
  border: 1px solid var(--separator)`), ui/src/task (`Composer.svelte` line
  192), ui/src/palette (search field), ui/src/settings (search field,
  number fields), ui/src/shell (`theme.css` `--separator`, `--s3`).
- **Scheme / size:** both; all sizes; default contrast.
- **Steps:** 1. At 640x400 light, open the plan task. 2. Find where "Message
  the agent" begins and ends, and where "Website only" ends. 3. Ctrl+K in
  dark. 4. Settings > Extras: find the "Research agents at once" field and
  the Search field.
- **Expected:** A field (where she types) and a button's shape show at 3:1
  against what is around them, at least in one of: fill, border, ring.
- **Actual:** Edge contrast, best of fill / border / ring:
  - Task composer: white box, 1 px `--separator` border = **1.24:1** light,
    1.28:1 dark. The Coordinator box and the phone's Reply field the same.
  - Secondary buttons ("Website only", "Deny", "Mark as read", "Add from
    folder…", "Needs you"): `--s3` fill 1.15:1 and border 1.24:1 light;
    1.20 / 1.28:1 dark.
  - Palette search field: fill only, **1.02:1** dark, 1.0 to 1.15:1 light.
  - Settings search: 1.15:1 light, 1.20:1 dark. The number field
    "Research agents at once": `--s3` on the `--s2` group, about 1.1:1.
  - The top bar's "Search or run": 1.21:1 light, **1.05:1** dark.
  - Every `.btn.quiet` (More, Other, Settings, Model, Add context) has no
    edge at all (1.0:1); fine for a labelled word, but the icon-only ones
    (More "…") are found by the glyph alone.
  - Only the switches (inset ring 3.56:1) and the focused Coordinator box
    (accent ring) pass.
- **Why it matters for Halyna:** At 200% the composer is a white block on
  a white island; she clicks above or below it, or types into the wrong
  box. She cannot tell "Website only" from the card under it without
  reading the label first.
- **WCAG:** 1.4.11 Non-text Contrast (fields need a visible boundary)
- **Suggested fix:** A separate token for the edge of fields and secondary
  buttons, say `--ctl-edge`, at 3:1: `rgba(40, 30, 10, 0.5)` in light
  (3.24:1 on white, 3.07:1 on `--page`) and `rgba(255, 245, 230, 0.36)` in
  dark (about 3.2:1 on `--s1`). Use it in `buttons.css` (`.btn` border),
  `Composer.svelte` line 192, the palette and Settings fields. Keep
  `--separator` for the lines between areas, so Paper's quiet hairlines
  inside panels stay. If the owner wants the default kept soft, apply
  `--ctl-edge` to fields only (the boundary WCAG asks for) and to buttons
  under `prefers-contrast: more`.
- **Size:** small fix (token); flow change if the owner wants a softer
  default for buttons.

### LVP-3 major: `prefers-contrast: more` leaves islands, cards, popovers and chosen fills unchanged

- **Area:** ui/src/shell (`theme.css`, the two `@media (prefers-contrast:
  more)` blocks after the type tokens; `--island-ring`, `--card-shadow`,
  `--shadow`, `--sel`), ui/src/agents (`NeedsCards.svelte` line 182),
  ui/src/shell (`ListShell.svelte` line 602).
- **Scheme / size:** both; 1280x800 and 640x400.
- **Steps:** 1. Emulate `prefers-contrast: more`, dark (her night set-up).
  2. Open the plan task. 3. Look at where the list ends and the task
  begins, and at the "Needs you" popover. 4. Repeat in light.
- **Expected:** Her contrast setting strengthens every edge Paper draws
  with a hairline: islands, cards, popovers, the chosen fill.
- **Actual:**
  - Only `--text-2`, `--text-3` and `--separator` change. The control
    borders rise to 3.24:1 light and 3.62:1 dark, the header line darkens,
    the focused splitter shows.
  - The islands keep `--island-ring` at alpha 0.07 to 0.09: list and
    centre against the window = **1.19:1** light and dark; the fills alone
    are 1.24:1 light (white on #e9e7e2) and **1.05:1** dark (#1b1a18 on
    #161514) (`lvp3-islands-unchanged-dark-contrast-more.png`).
  - The question card's ring (`--island-ring`) on the white centre: about
    1.17:1 light.
  - Popovers and menus keep the 0.08 to 0.09 ring of `--shadow` and
    `--card-shadow` (see LVP-5).
  - `--sel` (LVP-1) unchanged.
- **Why it matters for Halyna:** She turns on high contrast precisely
  because she loses panel edges at night. With it on, the panels still
  melt into the window and into each other; only the small things got
  stronger.
- **WCAG:** 1.4.11 Non-text Contrast (for the card and popover edges);
  otherwise a preference that does not do what it says
- **Suggested fix:** In both increased-contrast blocks of `theme.css` add
  `--island-ring: 0 0 0 1px var(--separator);`, the same ring inside
  `--card-shadow` and `--shadow`, and a stronger `--sel` (or the ring from
  LVP-1). One token block, no component change. Extend `theme.test.ts` so
  every edge token is checked at 3:1 under `contrast: more`.
- **Size:** small fix

### LVP-4 major: The phone app ignores a larger system font for its body text, buttons and fields; only the captions grow

- **Area:** ui/src/mobile (`mobile.css` lines 9, 23, 28, 47: `16px`,
  `15px` in px; the captions use the rem type tokens from `theme.css`).
- **Scheme / size:** both; 390x844.
- **Steps:** 1. Pair the phone (fake listener), start a task that asks
  first ("Fix the typo in the readme", access `ask_first`). 2. Open the
  task. 3. Set the root font to 24 px (what a larger default font does)
  and look at the approval card.
- **Expected:** All text grows together: the agent's message, Deny,
  Allow, Reply and Send at least as much as the captions.
- **Actual:** Body text stays 16 px. The approval heading grows to 30 px
  and the caption "Always allow is on your computer." from 12 px to 18 px,
  so the least important line on the card is now larger than "Deny",
  "Allow", the agent's message and the Reply field
  (`lvp4-phone-large-text-body-stays-16px.png`). Font-size histogram at
  root 24 px: 30 px ×2, 21 px ×2, 18 px ×1, 16 px ×7, 15 px ×1.
  At 150% zoom (260x563) the page reflows without sideways scrolling;
  only the title is cut ("Fix the typo i…").
- **Why it matters for Halyna:** On the phone she uses a large system font,
  not zoom. The buttons she must press to approve a command and the reply
  she must read stay small.
- **WCAG:** 1.4.4 Resize Text
- **Suggested fix:** In `mobile.css` use `1rem / 1.5rem` for the body and
  fields and `1rem` / `0.9375rem` for the button sizes, the same rule
  `theme.css` already follows ("In rem … a larger system or browser font
  scales all text"). On iOS also set `font: -apple-system-body` on `html`
  under `@supports`, so Dynamic Type reaches the page. Let the task title
  wrap to two lines instead of the ellipsis.
- **Size:** small fix

### LVP-5 minor: In light, white popovers and menus lie on white islands with a 1.19:1 edge

- **Area:** ui/src/shell (`theme.css` `--shadow`, `--card-shadow`,
  `--menu`), the Needs you popover, the palette, the More and access
  menus.
- **Scheme / size:** light; worst at 640x400.
- **Steps:** 1. At 640x400 light, open the plan task. 2. Press "Needs you ·
  1". 3. Press Ctrl+K.
- **Expected:** The popover's edge is clear against the white centre
  under it (3:1), so she knows what is the popover and what is the page.
- **Actual:** The popover is `rgba(255, 255, 255, 0.92)` with a 1 px ring
  `rgba(40, 30, 10, 0.09)` = **1.19:1** over the white centre; the shadow
  is soft (`-18px` spread) and fades at its sides. At 200% the popover
  covers the task header, and "Coordinator › Plan and…" runs straight
  into its row (`lvp5-needs-popover-200-light.png`). In dark the menus are
  `--s4` on `--s1` and read well.
- **Why it matters for Halyna:** She sees part of the screen; a popover
  without an edge looks like more page, and she reads its row as part of
  the task header.
- **Suggested fix:** Raise the ring in `--shadow` and `--card-shadow` in
  light to `rgba(40, 30, 10, 0.22)` (about 1.6:1, still Paper's look) and
  to the `--separator` value under `contrast: more` (LVP-3); or give
  menus `--s0` instead of white so the fill differs from the islands.
- **Size:** small fix

### LVP-6 minor: The Activity tab's times are small text in `--text-3` (3.71:1)

- **Area:** ui/src/access (`DidAlone.svelte` line 163, `time { color:
  var(--text-3) }`).
- **Scheme / size:** light 3.71:1, dark 3.80:1; 13 px.
- **Steps:** 1. Let "Fix the typo in the readme" finish. 2. Open the side's
  Activity tab ("3 steps it took without asking you").
- **Expected:** 4.5:1, as `theme.css` says: `--text-3` is for icons and
  large text only. `AuditLog.svelte` line 393 already moved its times to
  `--text-2` for this reason.
- **Actual:** "23:04" in `rgb(137, 132, 124)` on white, 13 px = 3.71:1.
- **Why it matters for Halyna:** Small grey text is the first thing she
  loses; the time is how she tells which step came last.
- **WCAG:** 1.4.3 Contrast (Minimum)
- **Suggested fix:** `color: var(--text-2)` (about 7:1 on white). A lint or
  `theme.test.ts` check that `--text-3` never colours text under 18 px
  would stop the next one.
- **Size:** small fix

### LVP-7 minor: At 200% "Send 1 answer" starts hidden under the Coordinator box

- **Area:** ui/src/coordinator (`Page.svelte`, `Questions.svelte`),
  ui/src/centre (`Centre.svelte` dock).
- **Scheme / size:** both; 640x400.
- **Steps:** 1. At 640x400 dark, give "Plan and add Sign in with Apple".
  2. Wait for "These questions wait for you".
- **Expected:** After the questions appear, "Send 1 answer" is in sight,
  or the view scrolls to it.
- **Actual:** The page scrolls now (LV-1 is fixed), but the view stops with
  "Send 1 answer" at y=278 and the box's frame from y=306: only a pale
  accent sliver of the button shows above the box. One wheel notch brings
  it to y=255.
- **Why it matters for Halyna:** The sliver reads as a decoration; she
  does not know an answer is ready to send until she scrolls.
- **Suggested fix:** When the question list appears or changes, scroll its
  Send button into view (`block: "nearest"`), as the page already does for
  new messages.
- **Size:** small fix

### LVP-8 minor: At 200% Settings keeps its two columns; the page list takes 40% of the width

- **Area:** ui/src/settings (`Settings.svelte`, `.window` layout).
- **Scheme / size:** both; 640x400.
- **Steps:** 1. At 640x400 press Ctrl+,. 2. Open Extras > Extensions, then
  General.
- **Expected:** Below about 760 px the page list folds (a back row or a
  select), as the task list became a drawer, and the page gets the width.
- **Actual:** The list keeps about 255 of 608 px. "Devices" is below the
  fold of the list; General's rows wrap ("Allow them for Ovra in your
  system's settings." on two lines) in a 330 px column.
- **Why it matters for Halyna:** Every Settings page at 200% is a narrow
  strip; she scrolls twice as much and the toggles sit far from their
  labels.
- **Suggested fix:** Under `max-width: 760px`, show either the list or the
  page: the list first, a page opens over it with the "‹ Extras" back row
  that Extensions already has.
- **Size:** flow change

### LVP-9 polish: In dark, the palette's matched letters on the chosen row are 4.44:1

- **Area:** ui/src/palette (match highlight `--accent` on `--sel-focus`
  over `--menu`).
- **Scheme / size:** dark; any.
- **Steps:** Ctrl+K, type "set".
- **Actual:** The bold accent letters in the chosen row: 4.44:1. All other
  palette text passes.
- **Suggested fix:** Use `--text` with weight 700 and an underline for
  matches on the chosen row, or lower `--sel-focus` alpha to 0.12.
- **Size:** small fix

### LVP-10 polish: Extensions' one button is the small size on an empty page

- **Area:** ui/src/extensions (`ExtensionsPane.svelte`).
- **Scheme / size:** both; any.
- **Steps:** Settings > Extras > Extensions.
- **Actual:** The page holds "Add from folder…" as a `.btn.sm` (28 px,
  13 px text) with a 1.24:1 edge, at the top left of an empty white pane.
  At 200% it is still the smallest text on the page. (The list of added
  extensions and their screens are planned, E3+; not judged.)
- **Suggested fix:** Use the default size (`.btn`, 34 px, 14 px) for the
  page's only action.
- **Size:** small fix

### Earlier findings

- Fixed: LV-1 (2026-12-05 access). At 640x400 the Coordinator page scrolls
  and its box stays in the window (box at y=323 to 390).
- Fixed: LV-2. At 320x256 the centre is 304 px wide; the list is a drawer.
- Fixed: LV-7. The desktop type tokens are in rem now (the phone is not,
  LVP-4).
- Changed: LV-3. In forced colours the checked "Balanced" is now filled
  with no border while the others have a white border; told apart by
  shape, not by the system Highlight.
- Still open: LV-4. At 640x400 the pinned steps still lie over the
  conversation; a half-hidden "Reply" shows under "Read how sign-in works
  now".
- Still open: LV-5. At 640x400 Show changes opens the side's summary with a
  second "Show changes · 3"; no diff line in sight.
- Not a finding: CSS `zoom: 2` on `html` at 1280x800 overlaps "Needs you"
  and the search field, because media queries still see 1280 px. The app
  zooms its webview (`shell/zoom.svelte.ts`), where the layout follows, as
  it does at 640x400.

## What worked well

- Text holds in Paper: no text she must read is under 4.5:1 in light,
  dark, or increased contrast. The only text under it are the disabled
  "Start" and "Send" (3.2:1, exempt) and the cases above.
- Icons: every visible icon is 3:1 or more (lowest: the project chevron at
  3.06:1 light, the Settings row icons at 3.56:1). Switches have an inset
  ring at 3.56:1, or 6.9:1 under increased contrast.
- Focus: a 2 px `--accent` outline everywhere I tabbed (7.56:1 light,
  6.86:1 dark), with a 1 px gap that keeps it apart from the filled primary
  button. The splitter shows a 4 px accent bar.
- At 640x400 the layout works: list as a drawer, the side in full with
  "Task / Project", the decision bar on one row, the palette using the
  whole width.
- The phone app at 150% reflows without sideways scrolling, and the
  approval card has a 1 px `--warn` ring with a soft halo: the one card
  whose edge she never loses.
- The part chips show the chosen part with an accent ring and fill: the
  model for LVP-1.
