# Olena, the product designer: Paper style round (2026-12-05)

Build: b1f1e1c, headless, Chromium 158.0.8127.88, 1440x900, 1280x800, 1024x700,
760x700, phone app at 390x844 (touch). Light and dark through
`emulateMedia({ colorScheme })`, measured 450 ms after each switch.
Scope: the whole app in Paper (first screen, Coordinator page with a
conversation and a gathered question, task page with steps, parts, an
approval list and the review decision bar, side panel Changes / Files /
Terminal / Activity, task More menu, project menu, access menu, "How it
runs" menu, Model and effort popover, palette Mod+K and Mod+Shift+P, Needs
you, a toast, every Settings group including Settings > Extras > Extensions
with two extensions added, phone pairing / Tasks / task / Computer).
Fixtures: `small`. Extensions added over `ext.inspect` + `ext.add` from two
scratch folders (a formatter + linter, and a viewer).

## Summary

Paper mostly arrived: islands, buttons, the composer and own messages share
one radius and one tint in both schemes, and the light islands have their
ring and shadow. What breaks the look for Olena is underneath: every rem
size in the app is 6 % smaller than the token says, because the root font is
set to the body role, so reading text is 14.06/22.5, not 15/24, and it sits
next to 61 fixed px sizes. Beyond that, "chosen" is drawn four different
ways (one of them invisible in light), menus come in two surfaces, Settings
cards dissolve into the white sheet, and a few screens show three or four
accent fills where Paper wants one.

## Findings

### DSP-1 major: The whole type scale renders 6 % small; body text is 14.06/22.5, not Paper's 15/24

- **Area:** ui/src/shell (`theme.css`)
- **Screen / scheme / size:** every screen except the phone app; both; all sizes.
- **Steps:** 1. Open the Coordinator page, send a message. 2. Read the computed
  style of a conversation paragraph and your own message (`li.you`,
  `.user_text`).
- **Expected:** `--t-body` = 15 px on a 24 px line (paper.css in the mockup says
  `400 15px / 24px`), captions 12, interface text 14, title3 17.
- **Actual:** paragraphs and own messages are `font-size 14.0625px, line-height
  22.5px`; chips 11.25 px; `--fs-ui` text 13.125 px; Settings title and pane
  title 15.94 px. Cause: `html, body { font: var(--t-body) }`
  (`theme.css:347-356`) also sets the root to 0.9375rem = 15 px, so every
  `rem` token after that is measured against 15, not 16. The 24 px line
  becomes 22.5 px and leaves the 4 px grid. On top of it, 61 rules set
  `font-size` in px (21 x 13px, 15 x 12px, 11 x 14px, for example
  `shell/ProjectSwitcher.svelte:307` 12px, `tree/FileTree.svelte` 11px) and
  do not shrink, so 13 px "fixed" text now sits beside 13.125 px "token"
  text that was meant to be 14.
- **Why it matters for Olena:** the type scale is the first thing she checks in
  a new style; the app cannot match its own mockup or Figma file, and any
  spacing she asks an agent to tune is tuned against wrong numbers.
- **Suggested fix:** keep the root at the browser's size: `html { font-size:
  100% }` and put `font: var(--t-body)` on `body` only. Then move the px
  `font-size` rules to `--fs-ui` / `--fs-ui-sm` or a type role (a lint rule in
  `just check` can forbid `font-size: <n>px` outside `theme.css` and
  `mobile/`).
- **Size:** small fix (one rule; the px sweep is a follow-up).

### DSP-2 major: "Chosen" has four looks; in light, the side panel's chosen tab is 1.03:1 against its track

- **Area:** ui/src/shell (`theme.css` `.seg`), ui/src/side (`Side.svelte:750-755`),
  ui/src/levels (`LevelMenu.svelte:151-170`), ui/src/list (`List.svelte:356-358`)
- **Screen / scheme / size:** side panel tabs and Task / Project switch, Model
  and effort popover, list; light (tabs), both (the rest); 1440x900.
- **Steps:** 1. Open a task, open the side panel, pick Activity. 2. Open the
  composer's sliders button (Model and effort). 3. Compare with the
  Coordinator page's "Balanced" and the list's Coordinator row.
- **Expected:** one way to show "this one is chosen", visible without
  hunting, the same in both schemes.
- **Actual:**
  - Side tabs and Task / Project: the chosen one is `--sel` #efece7 on the
    `.seg` track `--s0` #ebe9e4: **1.03:1** in light (pixels 239,236,231 vs
    235,233,228). Only the 600 weight tells it apart, and the icon tabs have
    no text to be bold. In dark it is 1.27:1.
  - Model / Effort / Context: chosen is a **solid accent pill** (`999px`,
    `--accent` fill, white text). Three of them light up at once, next to
    the "Show changes · 3" primary: four accent fills in one view.
  - Kit toggles (`[aria-pressed]`, part chips "docs 1"): accent-soft fill +
    accent edge.
  - Coordinator row in the list: `--sel` + a 1 px accent ring; task rows:
    `--sel` only.
- **Why it matters for Olena:** "one accent per screen" is broken by a
  setting's value, and the place she most often switches (side tabs) shows
  no visible choice in light.
- **Suggested fix:** pick one: the kit's pressed look (accent-soft + accent
  edge, already 3:1 by its edge) for every segment, tab and choice chip.
  Concretely: in `theme.css` `.seg` chosen use `--accent-soft` with
  `box-shadow: inset 0 0 0 1px var(--accent)` (or give the light `.seg`
  chosen fill `--s1` plus `--island-ring`, the Paper "sheet on desk" look);
  in `LevelMenu.svelte` drop the solid accent and the 999px radius
  (`--r-control`, see DSP-3).
- **WCAG:** 1.4.11 Non-text Contrast (state indicator of the side tabs).
- **Size:** small fix (tokens and two scoped styles).

### DSP-3 minor: Old radii and colours survive outside the tokens

- **Area:** ui/src/levels, ui/src/agents, ui/src/settings, ui/src/network,
  ui/src/policy, ui/src/notify, ui/src/terminal, ui/src/browser
- **Screen / scheme / size:** Model and effort popover, Coordinator report
  chips, Settings > Access > Folders / Sites / Keys / rules, toasts; both; all.
- **Steps:** 1. Open each screen named. 2. Read `border-radius` of controls.
  3. `grep` `ui/src` outside `theme.css`.
- **Expected:** buttons, fields, selects, segments on `--r-control` (8 px);
  only dots, meters, switches and count badges round; colours from tokens.
- **Actual (measured and grepped):**
  - Pill controls: `levels/LevelMenu.svelte:154` `.seg { border-radius: 999px }`
    (13 radio segments, 27 px tall, a height no other control has);
    `agents/ReportSections.svelte:185` `.chip { border-radius: 999px }`;
    tag pills `access/AccessMenu.svelte:378` ("Suggested on this computer")
    and `agents/setup/Accounts.svelte:297`.
  - 10 px controls: "Folder's full path" input `rad=10px h=31` and the Access
    select `rad=10px h=34` in Settings > Access, from `var(--radius)` in
    `settings/FoldersPane.svelte:181`, `network/NetworkPanel.svelte:214,246,262`,
    `network/KeysPane.svelte:349,373,398`, `policy/PolicyPanel.svelte:360,390`.
    The input is also 31 px tall where every other field is 34.
  - Literal radii: `notify/Notifications.svelte:559` toast `10px` (cards are
    `--r-lg` 12), `browser/BrowserButton.svelte:73` `8px`.
  - Old names: 81 uses of `--radius*` in 42 files (the "until every area uses
    the ones above" aliases).
  - Colours: `terminal/TerminalView.svelte:72-76` fall back to the old palette
    (`#2b3039`, `#6a727e`, the old cyan accent `#5fbfdc`);
    `agents/Transcript.svelte:730` and `agents/FindBar.svelte:88` use black
    shadows `rgba(0,0,0,.3/.16)` where Paper's light shadows are warm
    `rgba(50,40,20,...)`; the select chevron in `theme.css` is a fixed `#888`
    in both schemes. (`remote/PhonePane.svelte:158` `#fff` behind the QR code
    and the `#000` mask in `ApprovalBox.svelte:610` are fine.)
- **Why it matters for Olena:** a pill next to an 8 px button, or a 31 px field
  next to a 34 px select, is the "buttons of different heights in a row"
  she spots first.
- **Suggested fix:** `--r-control` for every control above; `--r-lg` for the
  toast; replace `--radius` in the four Settings panes; read the terminal
  colours from tokens with no hex fallback; a `--shadow-float` token for the
  two floating buttons; finish the `--radius*` rename and drop the aliases.
  A `check` rule that forbids hex/rgba and `999px` outside `theme.css` keeps
  it that way.
- **Size:** small fix.

### DSP-4 minor: Menus come in two surfaces; context menus are grey cards, popovers and the palette are white sheets

- **Area:** ui/src/menu (`ContextMenu.svelte:140`), ui/src/shell (`ProjectSwitcher.svelte`)
- **Screen / scheme / size:** task More, project menu (grey) vs "How it runs",
  access menu, palette (white); light; 1440x900.
- **Steps:** 1. Open the task's More menu. 2. Open "How it runs" in the
  Coordinator composer, then Mod+K.
- **Expected:** one menu surface (`--menu`, white at 92 % with blur in light).
- **Actual:** ContextMenu paints `background: var(--s4)` = #e6e3dd (1.28:1
  against the white island), no blur; Popover and Palette use `--menu`. The
  project menu's rows are 38 px apart, the More menu's 28 px. In dark both
  are close to each other, so it only shows in light.
- **Why it matters for Olena:** two menus a second apart look like two apps;
  the grey one reads as the pre-Paper style.
- **Suggested fix:** `background: var(--menu); backdrop-filter:
  var(--menu-blur)` in `ContextMenu.svelte`, the same row height (`--row`)
  in the project switcher.
- **Size:** small fix.

### DSP-5 minor: Settings cards are `--s2` on the white `--s1` sheet with no edge: 1.04:1, the groups dissolve

- **Area:** ui/src/settings (`Settings.svelte:797-805`)
- **Screen / scheme / size:** every Settings group; light (dark 1.06:1 reads
  slightly better); 1280x800, 1024x700, 760x700.
- **Steps:** 1. Open Settings > General or Access in light.
- **Expected:** Paper's own rule for light (theme.css header): white areas
  "differ by their edge (`--island-ring`)", not by tone.
- **Actual:** `.box` and `ul.rows` are #fbfaf8 on #ffffff (**1.043:1**), with no
  ring or shadow. "Folders", "What leaves this computer" and "Always asks"
  read as loose lines with chevrons; group gaps are the only structure. The
  Access level box also starts its text 8 px further in (x=444) than every
  other card (x=436).
- **Why it matters for Olena:** grouping is hierarchy; without it the long
  panes are a column of grey text.
- **Suggested fix:** in light give the cards `box-shadow: var(--island-ring)`
  (or `0 0 0 1px var(--separator)`), keep `--s2`; align the Access box
  padding to `--pad-panel`.
- **Size:** small fix.

### DSP-6 minor: An extension's page stacks two back links and shows the extension's name smaller than the pane title; commands wrap mid-flag

- **Area:** ui/src/extensions (`ExtensionsPane.svelte`), ui/src/settings
- **Screen / scheme / size:** Settings > Extras > Extensions > Acme tools; both;
  1280x800 (also at 1024 and 760).
- **Steps:** 1. Add two extensions. 2. Open Settings > Extras > Extensions.
  3. Open one.
- **Expected:** one back step and one title per page, like every other
  Settings sub-page (title "Acme tools 1.2.0", back "Extensions").
- **Actual:** "< Extras", then the title "Extensions" (15.94 px), then
  "< Extensions", then "Acme tools 1.2.0" as a small 600-weight caption: the
  thing you are looking at is the smallest heading. Sentences show raw
  backticks and wrap inside a command ("`prettier -` / `-stdin-filepath
  <file>`"), in the proportional font; the bullets hang outside the card's
  16 px padding. The list rows read the same way (quotes and backticks
  verbatim). The empty pane is a lone 28 px "Add from folder…" button under
  the title, the only Settings pane whose action is not inside a card.
- **Why it matters for Olena:** this page is new and will be copied by the
  next panes; it breaks the Settings hierarchy and wraps text badly.
- **Suggested fix:** make the extension page a real child pane
  (`parent: "extensions"` in Settings' pane list) so the shared header shows
  one back link and the extension's name as the pane title; render
  `` `...` `` spans as `<code>` with `white-space: nowrap` (or let the core send
  the command as its own field); `list-style-position: inside` or padding
  for the bullets.
- **Size:** small fix (child pane) / flow change if the extension page must
  stay inside ExtensionsPane (then hide the pane's own back and title while
  it shows).

### DSP-7 minor: Three or four equal primaries on one screen (approval list, Model and effort)

- **Area:** ui/src/approvals (parts ask rows), ui/src/levels
- **Screen / scheme / size:** task page with three parts asking; both; 1440,
  1024, 760.
- **Steps:** 1. Settings > Access > Ask first. 2. Tell the Coordinator "Write
  the notes". 3. Open the task.
- **Expected:** one accent fill the eye lands on.
- **Actual:** three identical accent "Allow once" buttons, one per part row,
  plus their three "Deny" and three "Details"; at 760 the same nine
  buttons take the full width. (The level popover's three accent pills are
  in DSP-2.)
- **Why it matters for Olena:** with three equal primaries none is primary.
- **Suggested fix:** alternative A: rows get secondary "Allow once", and one
  primary at the card's foot ("Allow all 3", when the requests are the same
  kind). Alternative B: only the first row's Allow is primary; the others
  turn primary as they move up.
- **Size:** flow change.

### DSP-8 polish: The title bar cuts the branch to "m." at 1024 while the search field keeps 360 px

- **Area:** ui/src/shell (title bar)
- **Screen / scheme / size:** all; both; 1024x700.
- **Steps:** 1. Resize to 1024x700 with a project open.
- **Expected:** a 4-letter branch name fits; the search field gives way first.
- **Actual:** "demo-a…" and "m." (branch button 52 px wide, needs 113),
  search field 360 px. At 760 the Search icon is a white filled square
  next to a bare Settings gear: two icon buttons, two looks.
- **Why it matters for Olena:** "text that wraps badly" at a common laptop size.
- **Suggested fix:** let the search field shrink (`flex: 0 1 360px; min-width:
  200px`) before the project and branch buttons; same quiet style for the
  two icon buttons at narrow widths.
- **Size:** small fix.

### DSP-9 polish: The review decision bar floats 26 px in from the column and is not centred

- **Area:** ui/src/task (review dock)
- **Screen / scheme / size:** task ready for review; both; 1440 (side closed and open).
- **Steps:** 1. A task is Ready for review. 2. Compare the bar to the composer
  and the conversation.
- **Expected:** the bar lines up with the column (left edge or right edge,
  as the composer's Send does) or is centred on it.
- **Actual:** side closed: bar 510-852 px, column 484-1252 px; side open: bar
  346-688, column 320-960. Neither edge nor centre matches. In the transcript
  the icon rows ("Asked a question", "Started part lint") put their icon at
  x=484 while chevron rows start at 488-492, labels at 507 vs 508.
- **Why it matters for Olena:** the main action of the screen sits on no line.
- **Suggested fix:** align the dock to the column's right edge (where the
  composer's send button is) or to its left edge without the extra inset;
  give icon rows the same 16 px leading slot as chevron rows.
- **Size:** small fix.

### DSP-10 polish: On the phone, your own messages sit on the warm desk and read as a grey bubble

- **Area:** ui/src/mobile (`Task.svelte:263-270`)
- **Screen / scheme / size:** phone task; light; 390x844.
- **Steps:** 1. Pair a phone, open a task, send a reply.
- **Expected:** Paper's ink tint ("your words in ink, not a grey bubble"), as
  on the desktop (accent-soft over white = 236,238,250).
- **Actual:** accent-soft over `--page` #e9e7e2 = 216,216,223, a neutral grey
  (1.15:1). The approval card and the reply box are white sheets, the
  conversation is not, so cards and conversation use two grounds. The
  status line says "Run ls -la" in the sans font while the step below uses mono.
- **Why it matters for Olena:** the phone should look like the same product.
- **Suggested fix:** put the conversation on a `--s1` sheet (as the desktop
  centre island) or give `.you` a stronger tint on the phone
  (`color-mix(in srgb, var(--accent) 14%, var(--s1))`); `<code>` for the
  command in the status line.
- **Size:** small fix.

Still open: CV-6 ("Ready for review" is accent in the list, warm in "These
wait for you" on the Coordinator page and in the Needs you popover).

## What worked well

- Islands in light: white sheets with the hairline ring and the 1-3 px shadow
  on list, centre and side, 8 px apart; in dark they separate by tone as the
  theme says.
- Own messages share one look on the Coordinator page and the task page,
  in both schemes: accent-soft, 12 px radius, 12/16 padding.
- The kit buttons are consistent: every `.btn` measured is 8 px radius, 28,
  34 or 38 px tall, and disabled primaries turn flat grey instead of pale blue.
- The first screen has exactly one primary ("Choose folder…"), and the
  Coordinator page's only live primary is "Send 1 answer".
- The phone app keeps 16/24 text, 44 px targets and the same radii.
- The Extensions list itself (name, one line, switch, in one card) matches
  the other Settings rows.
