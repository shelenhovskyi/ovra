# Tokens

All values live in `ui/src/shell/theme.css`. Components use tokens only; no
hex values, no stray sizes. The look is "Paper" (owner, 2026-12-05; the
proposal with the other directions: /mnt/project-files/ovra/visual-style-2026-12/):
warm neutral surfaces, one ink-blue accent, modest radii, calm reading type.

## Type

15 body on a 24 px line (conversations are read, not scanned), 14 for the
interface's own text, 12 for key caps and badges. Roles get
names so every area uses the same pairs. A rule that sets only a size uses
`--fs-ui` (14) or `--fs-ui-sm` (13), never a px value.

| Token          | Size / line | Weight | Use                                                  |
| -------------- | ----------- | ------ | ---------------------------------------------------- |
| `--t-caption`  | 12 / 16     | 500    | key caps, badges, status bar, section labels         |
| `--t-small`    | 14 / 20     | 400    | secondary text, menu items, tooltips, chrome buttons |
| `--t-body`     | 15 / 24     | 400    | rows, transcript, approvals, forms                   |
| `--t-headline` | 15 / 22     | 600    | panel titles, task titles                            |
| `--t-title3`   | 17 / 24     | 600    | card titles ("Run npm test")                         |
| `--t-title2`   | 20 / 28     | 600    | sheet and settings pane titles                       |
| `--t-title1`   | 28 / 34     | 650    | start screen heading only                            |
| `--t-side`     | 14 / 22     | 400    | an agent's conversation in the side (`--fs-side` 13) |
| `--t-talk`     | 16.5 / 1.65 | 400    | a conversation's words: the agent's and the person's |
| `--t-line`     | 13 / 20     | 400    | lines about the work in a conversation: tasks, steps |

A conversation (the Coordinator page, a task's chat) has three looks and no
more (owner picked prototype E, 2026-12-10): the person's words in a
`--bubble` with `--r-bubble`, whatever they answered with (typed, a picked
option, Done, Skip); the agent's words as plain `--t-talk` text; and every
line about the work in `--t-line` `--text-2`, with a hook and its state as a
glyph at the end, never a coloured word. A card that waits for the person
has a 1 px `--separator` edge and `--r-xl`.

- `body` line height is an exact `20px`, so rows land on the 4 px grid.
- `letter-spacing: -0.01em` from 14 px, `-0.02em` from 17 px (WebKit's
  `system-ui` applies SF's own tracking; this covers other faces).
- `font-variant-numeric: tabular-nums` on every number that updates or lines
  up: "2 of 3", badges, line numbers, diff stats, durations, costs, times.
- Section labels (Staged, Changes, Recent) are `--t-caption` at 600 in
  `--text-2`, sentence case. Never uppercase.

Fonts:

```css
--font: system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI Variable Text",
  "Segoe UI", Roboto, "Noto Sans", sans-serif;
--mono: ui-monospace, "SF Mono", Menlo, "Cascadia Mono", Consolas,
  "DejaVu Sans Mono", monospace;
```

## Spacing and sizes

```css
--sp-1: 4px; --sp-2: 8px; --sp-3: 12px; --sp-4: 16px; --sp-5: 20px; --sp-6: 24px;
--btn-gap: var(--sp-2);  /* between buttons in one row */
--ctl-sm: 28px;  /* header icon buttons, chips, small segmented */
--ctl:    34px;  /* buttons, fields, selects */
--ctl-lg: 38px;  /* title-bar search, composer button, sheet buttons */
--row:    32px;  /* tree, git, search rows */
--icon-sm: 16px; --icon: 18px;
```

```css
--sp-8: 32px; --sp-10: 40px; --sp-12: 48px; --sp-16: 64px;
--gap-island: var(--sp-2); /* between islands, and from the window's edges */
--pad-panel:  var(--sp-4); /* a panel's or card's content inset */
--pad-dialog: var(--sp-5); /* dialogs, sheets, Settings panes */
--gap-ctl:    var(--sp-2); /* between related controls */
--gap-group:  var(--sp-4); /* between groups */
```

Rules (owner, 2026-12-01: "not symmetric, extra space in many places"):

- Every padding, margin, gap and inset is a token. Only hairlines (1-2 px)
  and 0 are written as numbers. `scripts/check_spacing.py` (in `just
  check`) counts the other px values per file; `scripts/spacing-baseline.json`
  holds today's counts and only goes down (`--update` after a cleanup).
- One value per relation, both sides alike: what is 8 px on the left is 8 px
  on the right; a card's top and bottom insets match.
- Islands stand `--gap-island` apart and from the window's left, right and
  bottom edges. The title bar and status bar put their first and last items
  on the islands' content line (`--gap-island` + `--pad-panel` from the edge).
- Inside an island or card, text starts `--pad-panel` from the edge: header
  titles, row text, section labels. A round icon button at the end of a
  header or row stands `--sp-2` from the edge, so its icon lands near the
  same line.
- Rows are `--row` tall; the selection pill is inset `--sp-1` from the panel
  edge, so the row's own padding is `--sp-3`.
- Related controls stand `--gap-ctl` apart, groups `--gap-group`. A card's
  actions end on its `--pad-panel` line, never in a strip of their own.
- A button that draws a fill or an outline (its hover fill too) keeps
  `--sp-2` clear of a divider, the drawn edge of the box it sits in and the
  next filled control; inside a field or capsule that holds it, `--sp-1`.
  Give the room to the container's padding, never take it from the button's.
  `just ux tests/e2e/ux/clearance.ts` sweeps every screen for it.
- An icon-only button's icon sits in its middle, across and down, and fits
  the room its padding leaves: buttons take no padding from the browser
  (theme.css), so an icon button sized by width and height alone has all of
  it. `expectAccessible` checks it on every screen it visits
  (tests/e2e/centred.ts).
- Dialogs and Settings panes take `--pad-dialog`.
- Icons in one column share one axis: the rail's top and bottom buttons, a
  tree's folder and file icons, a menu's items.
- Every target is at least 24 px (WCAG 2.5.8).

## Reading width

```css
--read-w: 768px; /* a conversation's text, its header, its dock, and the code and tables in it */
```

Owner, 2026-12-02: on a wide window the task and Coordinator conversations
keep one column in the middle instead of running the window's width. The
owner compared it with the Claude app on a Mac (2026-12-02) and wanted the
same width: 768 px (48rem), about 110 characters of 15 px text a line.

- `Centre.svelte` sets `--centre-col: var(--read-w)` and `--centre-inset`,
  the side padding that holds the body to that column; the header's and
  dock's `.col` use the same width, so the title, the text and the reply box
  start and end on one line.
- Code blocks, tables and a step's output keep to the same column. Owner,
  2026-12-06: a code block reaching past the text's right edge read as text
  that slipped out of the column. Owner, 2026-12-07: nobody scrolls a block
  sideways to read it. A plain-text block (no language, `text`, `md`) wraps
  its lines; a code block keeps them, a shadow at the box's edge says more
  is there, and "Show all" under it wraps them and drops the height limit
  (`viewers/code-copy.ts`). A step's output still scrolls inside its box.
- With the side open, `ListShell`'s `--col-w` is the centre's column:
  `--read-w` on windows over 1600 px, 640 px up to 1600 and 520 px up to
  1360, so the side keeps room; the centre gives way first.
- When the frame is narrower than the column, the text fills it with
  `--pad-panel` on each side and nothing widens.
- The reply box sits `--sp-2` from the island's foot and from the
  conversation, not `--pad-panel`, and a one-line box is no taller than its
  buttons plus `--sp-2` round them. Owner, 2026-12-06: as close to the edge
  as in the Claude app.

## End of a scroll

```css
--scroll-end: var(--sp-8);       /* after the last item of a list, panel or page that scrolls */
--scroll-end-chat: var(--sp-12); /* after a conversation's last line */
--scroll-end-pop: var(--sp-4);   /* after a menu's or popover's last item, only while it scrolls */
```

Owner, 2026-12-08: whatever scrolls (the task list, the conversations, the
side panels, Files and Git, Settings, menus, the phone app) keeps a clear gap
after its last item, so the end of a scroll reads as the end, not as a view
that froze.

- The room is the scroller's own padding-bottom, inside the box that
  scrolls: while scrolling, content still passes right up to its edge (the
  reply box, owner 2026-12-07); only the scrolled-to-end state shows the gap.
- A menu or popover sized to its content takes `{@attach scrollEnd}`
  (`ui/src/kit/scroll-end.ts`) and adds `var(--end-room, 0px)` to its
  padding-bottom: the room shows only once it is long enough to scroll, so a
  short one keeps its even inset. A `Popover` card inside a scrolling `.place`
  picks it up by itself.
- Code, command output, fields, the terminal and the editor scroll as they
  are; a box like them that is not a `pre` takes `data-scroll-end="none"`.
- Checked by `tests/e2e/scroll-end.ts`: `expectScrollEnds` in e2e (the
  Coordinator and a task), and `just ux tests/e2e/ux/scroll-ends.ts
  --fixtures harsh`, which opens every side panel, menu and Settings group
  with long content (also reported by the `overflow.ts` and `harsh-list.ts`
  walks).

## Radii (concentric)

```css
--r-xs: 6px;    /* kbd, badges, inline code, row selection */
--r-sm: 8px;    /* menu item highlight, code blocks, small cards */
--r-md: 10px;   /* panels' inner cards, popovers */
--r-lg: 12px;   /* islands, cards: approval, composer, toasts, menus */
--r-xl: 16px;   /* palette, sheets */
--r-pill: 999px; /* dots, meters, switches, count badges */
--r-bubble: 20px; /* the person's words in a conversation */
--r-control: 6px; /* buttons, fields, selects, tabs, segments, icon buttons */
```

```css
--btn-edge: transparent; /* a secondary button's hairline: none, the fill says button */
--btn-weight: 400;       /* every button's label; a primary one is +100 */
--r-box: var(--r-lg);    /* a group of Settings rows */
--box-pad: var(--sp-5);  /* that group's inset */
--box-row: 56px;         /* its rows' least height */
--btn-min: 96px;         /* a button at a Settings row's end, so a column lines up */
```

Owner, 2026-12-08 ("Obsidian proportions", B; study and variants in
/mnt/project-files/ovra/obsidian-proportions/): the calm of a quiet notes
app's settings comes from flat buttons with small corners, rows with room
round them and a column of equal buttons, not from bigger controls; heights
and type stay. Fields and selects keep `--ctl-edge`: a field needs an edge
to be found (3:1).

Rule: inner radius = outer radius minus inset, never below 4. A card of 12
with 4 px padding gets 8 px rows. Controls, icon-only buttons included, take
`--r-control`; only dots, meters, switches and count badges are round. These replace `--radius`, `--radius-sm` and the stray values.

## Colour additions

| Token              | Dark                    | Light                   | Use                                                                       |
| ------------------ | ----------------------- | ----------------------- | ------------------------------------------------------------------------- |
| `--sel`            | `#2b2a27`               | `#efece7`               | selection while the list is not focused                                   |
| `--sel-focus`      | `rgba(138,156,255,.16)` | `rgba(47,69,197,.10)`   | selection while the list is focused                                       |
| `--separator`      | `rgba(255,245,230,.09)` | `rgba(40,30,10,.11)`    | control edges; the hairline where two areas meet                          |
| `--menu`           | `rgba(44,42,39,.90)`    | `rgba(255,255,255,.92)` | menus, palette, tooltips over `backdrop-filter: blur(24px) saturate(1.6)` |
| `--selection-text` | `rgba(138,156,255,.30)` | `rgba(47,69,197,.18)`   | `::selection`                                                             |
| `--danger-soft`    | `rgba(255,107,152,.13)` | `rgba(140,13,51,.08)`   | danger chips, failed cards                                                |
| `--btn`            | `--s3`                  | `#ebe8e2`               | the fill of buttons and chips in the board's areas                        |
| `--btn-h`          | `--s4`                  | `#dfdbd4`               | that fill under the pointer                                               |
| `--waits`          | `--warn`                | `--warn`                | the warm colour, named for its one use (rule below)                       |
| `--waits-fill`     | `--warn`                | `#b86200`               | the waiting dot's fill: a graphic (3:1), lighter than the ready dot       |

- `--btn` and `--btn-h` exist because of the light theme: `--s3` on `--s1`
  does not show there, so a button had no fill. Dark keeps `--s3` and `--s4`.
  `--text` keeps 4.5:1 on both; `--text-2` and `--waits` on `--btn` only, so
  a hovered button's words are `--text`.
- `--waits` is only for what waits for you: a card's state line under "Needs
  you", the "Needs you" count in the top bar, and the state word of an open
  sheet. Nothing else is warm: not Working, not a result line, not a border
  or a fill. Warnings that are not waiting on the person keep `--warn`.

State colours (`--accent`, `--warn`, `--ok`, `--danger`) stay apart for
colour-blind eyes (simulated protanopia, deuteranopia and tritanopia: ΔE 18 in
the dark theme, 10 in the light one, where 4.5:1 leaves less room) and the
waiting and ready dots differ by 8 L* in lightness; `theme.test.ts` checks
both. Every state also has its own glyph shape, so colour is never the only cue.

In the light theme the islands (`--s1`) and the editor (`--s2`) are nearly the
same white: sheets on a warm desk, set apart by `--island-ring` (a hairline
and a breath of shadow), not by tone. Your own messages are tinted
`--accent-soft`, the agent's words stand on the sheet.

Earlier light-theme fixes (Quiet, kept for history):

```diff
- --warn: #a96d0c;   + --warn: #8a5806;
- --accent: #0b80a8; + --accent: #08769c;
- --ok: #23885a;     + --ok: #1d7a50;
- --com: #98a0aa;    + --com: #6f7884;   /* dark: #59636f -> #7a8491 */
- --s2: #fbfcfd;     + --s2: #ffffff;    /* editor = text background */
- --s0: #eef1f4;     + --s0: #e8ebef;    /* chrome one clear step below panels */
- --s4: #dde1e7;     + --s4: #ffffff;    /* light menus are white with a shadow */
```

Media queries:

- `prefers-contrast: more`: `--text-2` moves toward `--text`, `--text-3`
  takes `--text-2`, and the `--separator` lines between areas get stronger.
- `prefers-reduced-transparency: reduce` and forced colours: `--menu` is the
  opaque `--s4`, no blur.

## Motion

```css
--dur-1: 100ms;  /* press colour */
--dur-2: 160ms;  /* tooltip and menu fade, chevron rotate */
--dur-3: 240ms;  /* panel fold, tab insert, toast */
--dur-4: 320ms;  /* palette and sheet entry */
--ease-out: cubic-bezier(0.22, 1, 0.36, 1);
--ease-in-out: cubic-bezier(0.65, 0, 0.35, 1);
--spring: linear(0, .049, .157, .285, .411, .526, .624, .706, .772, .825, .867,
  .899, .924, .943, .957, .968, .976, .983, .987, .99, .993, .995, .997, 1);
```

- Entries use `--ease-out` or `--spring`; exits take 70 % of the entry time,
  opacity only.
- Style: "Calm" (owner's pick from the motion prototype, 2026-12-02,
  `/mnt/project-files/ovra/redesign-2026-12/animations`): short ease-out
  fades and small rises, no overshoot, nothing that loops except the working
  ring and the thinking dots. Only transform, opacity and clip-path move, so
  text never reflows on the way (FLIP, `ui/src/kit/motion.ts`); the one
  exception is the list's empty selection fill, which also eases its height.
- Where things move: list rows glide to a new place over `--dur-3` and a new
  row rises 6 px; the open row's fill slides to the row opened; a glyph that
  just became ready or done pops in; the Needs you count rolls and the button
  warms once when it grows. Another task in the centre fades in, its body
  rising 4 px. The side comes in 12 px from the right; Half and Full open
  from where the side was as a growing mask; another side tab fades in. An
  approval or question rises 9 px and a warm ring widens once. New lines in
  the Coordinator conversation and the agent's streaming text rise in; the
  palette drops 6 px from 98 % and new results fade in; new search results
  fade in. Settings rises 6 px from 97 % over `--dur-3`; popovers and context
  menus grow from 97 % with a fade over `--dur-2`; toasts rise 8 px over
  `--dur-3`; context chips grow from 90 % and the others close the gap.
  Buttons and rows fade their colour on hover over `--dur-1` (not under
  reduced motion). Typing and keyboard navigation (the palette's selection)
  get none.
- `prefers-reduced-motion: reduce`: all durations 0 except opacity fades of
  100 ms or less; loops (activity line, thinking dots, cursor) stand still.
- Loops in the Agents column: activity line 1.8 s, thinking dots 1.4 s with
  160 ms stagger, cursor blink 1.1 s `steps(2)`, live step text throttled to
  600 ms with a 120 ms crossfade.

## Icons

- **Lucide** (ISC). Copy the needed path strings into `ui/src/shell/icons.ts`
  (no runtime dependency) and add the ISC notice to the third-party notices.
  One family only: no Unicode glyphs (▸ ✕ ⇄) and no private drawings.
- 24 px grid, `stroke-width: 1.75`, round caps and joins, `currentColor`.
  16 px beside text, 18 px alone (rail, title bar). Gap to a label: 6 px at
  16, 8 px at 18.
- Mapping: Files `folder`, Search `search`, Git `git-branch`, Terminal
  `square-terminal`, Reviews `inbox`, Settings `settings`, More `ellipsis`,
  sidebar toggles `panel-left` / `panel-right`, swap `arrow-left-right`, new
  task `plus`, approval `shield-check`, no sandbox `shield-alert`, network
  `globe`, servers `server`, audit `scroll-text`, browser `app-window`,
  disclosure `chevron-right`.
- Meaning comes from the status dot or the word, never from icon tint alone.
  The one coloured icon is the warning shield in `--warn`.

## Themes

Paper (`ui/src/shell/theme.css`) is the base look. A theme is data, never
CSS: colour tokens for the dark and the light scheme, plus corners, density,
fonts and text size (`ui/src/look/themes.ts`). `look/look.svelte.ts` sets
`data-scheme` on `<html>` (the system's scheme, or Light or Dark from
Settings > General) and lays the chosen theme over theme.css in one
`<style id="ovra-theme">`; its rules carry `[data-theme]` and so outrank
theme.css. Tints, menu fill, edges and shadows follow the colours a theme
sets unless it sets them itself. Code that copies tokens (the terminal, the
fields' pill layer) listens with `onLookChange`; code that asks light or dark
reads `look.scheme`, never the system's media query (an open editor and a
drawn diagram take a new scheme when next opened). Before the module runs,
theme.css takes light tokens from the media query, so no dark frame flashes.

A theme file (`*.ovra-theme.json`, `look/file.ts`) keeps only known colour
tokens with colour values and font names of plain characters, so a file or
an agent's answer can change only how Ovra looks. `look/checks.ts` holds a
theme to the rules theme.test.ts holds Paper to (4.5:1 text, 3:1 icons,
state colours apart for colour-blind eyes); Fix moves only what fails.
