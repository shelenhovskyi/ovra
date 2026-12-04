# Design-lead critique: LINEAR and FIGMA (2026-12-03)

Material: walk screenshots 01-50 (dark, all), light 01, 02, 05, 08, 13, 19, 27, 33, 39, 41, plus their text dumps.
Causes checked in `ui/src` where noted (no edits). Items already in the 2026-12-02 summaries are left out unless
they are still plainly visible, and then they are marked "still visible".

## Linear - verdict

The bones are right: one list, one inbox count, a palette in the top bar, act-then-Undo, and quiet chrome.
But the list rows give their width to repeated status words, glyphs do not tell the states apart, and the core
verbs (Keep, Discard, Allow, Answer) are not reachable from the palette or from keys. That makes this a fast mouse app, not a keyboard-first one.

### LIN-1 Status words take the row, titles get cut

- Screens: 05, 08, 17, 27, 38
- Problem: Each row spends about 90 px of a 256 px list on a coloured word ("Wants approval" four times under a
  "Needs you" header in 05), so the titles get cut: "Fix the typo in ...", "Questions about Te...". At 1024 (38)
  even the word is cut mid-word ("Ready for revi...") and the title is down to "Write the ...". The word repeats what the section header and the glyph
  already say.
- Fix (flow): A) Rows show the glyph only. The word appears on the selected row and in the tooltip, and the
  title gets the full width (recommended: Linear's issue rows). B) Keep words but use one-word forms ("Approve", "Answer",
  "Review"), and drop them below 1200 px.
- Severity: high

### LIN-2 One glyph for different asks

- Screens: 05, 08, 12, 17 (light 05, 08)
- Problem: "Wants approval" and "Asks you" use the same filled amber dot, though one needs a yes/no and the
  other needs an answer. A Ready part has an accent-blue check next to an amber "Ready", so glyph and word use
  different colour roles. In light theme the amber dot turns into a heavy brown disc that is the darkest thing in
  the list.
- Fix (small): Give each state its own shape: approval = hand/shield, question = speech "?", ready = check,
  queued = dotted ring (already exists). Give the glyph and the word the same colour token. In light, use a ring or a
  lighter fill for the amber role.
- Severity: high

### LIN-3 The palette is not the hub (still visible)

- Screens: 29, 48
- Problem: The palette opens with two suggestions ("Next thing that needs you", "Tell the Coordinator") and the
  placeholder "Search files, or type > for commands". It finds no tasks (`palette/sources.ts` has no task
  source), and it offers none of the open task's verbs (Keep, Discard, Show changes, Allow once). A second palette,
  "Show all commands" Ctrl+Shift+P, sits next to Ctrl+K "Search or run".
- Fix (flow): A) Idle palette = the Needs you items (each one opens its task), then the open task's verbs,
  then recent tasks. Typing searches tasks, then files, then commands, with ">" as a filter, and Ctrl+Shift+P becomes an
  alias (recommended). B) Keep files-first, but add a "Tasks" group and the task's verbs as "Suggested".
- Severity: high

### LIN-4 The decision verbs have no keys; editor keys get the top spots

- Screens: 08, 12, 27, 48
- Problem: Settings > Keyboard opens with 40 "Everywhere" rows such as "Focus second editor group" and "Git: go to
  previous change". Keep (Ctrl+Shift+K) is the only decision verb with a key, and it sits in a "Review" group after
  "Git". Discard, Ask for changes, Show changes, Stop, Send answers and the next/previous task have none. Allow once and Deny work only
  while the request box has focus. The buttons show no key hints.
- Fix (small): Add a "Tasks" group first, with keys for Show changes, Ask for changes, Discard (Undo-able),
  Stop, Send answers, and Allow/Deny when a request is the open task's top item. Show the key in each button's
  tooltip. Move the editor groups below it.
- Severity: high

### LIN-5 Copy on the split task contradicts its own button

- Screens: 27, 29, 32
- Problem: The parts line says "3 parts changed NOTES.md. You can keep one version · ... · You kept docs", but
  the main button below says "Keep all 3", and after Undo (16) "You kept docs" is stale because docs is Ready
  again. It is also one run-on line of five clauses joined by "·" behind a tiny "▸".
- Fix (small): Make the line show the current state only, one clause per part ("docs · ready", "tests · ready",
  "lint · ready"). When parts conflict, the button says "Keep one..." and not "Keep all 3".
- Severity: medium

### LIN-6 Counts disagree across surfaces

- Screens: 29, 36, 39-50
- Problem: The top bar says "Needs you · 6", the toast says "1 approval waits", the list shows 2 asking rows and 4
  ready rows, the side toggle carries an unlabelled "3", and the Changes tab says "1". A count that means
  something different in each place cannot be trusted at a glance.
- Fix (small): Take one number from one source. The toast says "1 of 6 is an approval" or is dropped while
  the chip is visible. The toggle badge goes because the Changes tab already counts.
- Severity: medium

### LIN-7 Row menu is near-empty and offers the wrong verb

- Screens: 31
- Problem: The context menu on "Write the notes" (Ready for review) has only "Open" and "Stop". Stop does
  nothing for a finished task, and Keep, Discard, Archive and Rename are missing. The menu also covers the row's own
  status text.
- Fix (small): The row menu lists the same verbs as the task's More menu, filtered by state (Ready: Keep, Show
  changes, Discard, Archive, Rename). Anchor it at the pointer, below the row.
- Severity: medium

### LIN-8 Activity log: ragged columns and repeated warnings

- Screens: 33 (light 33)
- Problem: There are two right columns (the actor "lint / tests / Coordinator" and the time), and both are ragged. The time shows
  on some rows only, so the eye cannot scan. "Agent started without a sandbox" in amber appears 5 times in 20
  rows. Question rows dump the raw prompt: "Option 1: Light only (recommended). Leads to: Ready now Option 2:...".
- Fix (small): Use fixed columns (time | glyph | event | actor) with the time on every row in tabular figures. Say the
  sandbox warning once per task group header. A question row shows the question and the chosen answer only.
- Severity: medium

### LIN-9 Header meta line: mixed separators, all amber

- Screens: 08, 12, 18, 27
- Problem: "Wants approval · waiting under 1 min In your folder" mixes a middle dot with a double space and
  sets all three facts in amber. A Ready task reads "Ready for review · waiting under 1 min", but nothing is waiting on
  the agent.
- Fix (small): Use one separator. Only the state word takes the state colour; the time and "In your folder" use
  text-2, and the folder fact becomes a neutral chip. Drop "waiting" on Ready.
- Severity: low

### LIN-10 Decision bar: verbs scattered across the width

- Screens: 12, 13, 17, 27, 38
- Problem: Discard sits alone at the far left, "..." floats in the middle gap, and the other three buttons sit at the right.
  The hand travels 600 px, and at 1024 (38) the bar silently drops to "..." + "Keep all 3".
- Fix (small): Put all the verbs in one right-aligned group: "..." | Discard | Ask for changes | Show changes |
  Keep. Discard keeps its danger text colour. When narrow, fold the middle buttons into "..." in a fixed order.
- Severity: low

### LIN-11 "Coordinator" four times on one screen

- Screens: 02, 03, 05
- Problem: The empty Coordinator page names "Coordinator" in the list row, the page title, the message author
  and the mode chip, under two standing setup banners. The chip uses a git-branch icon while the row uses an
  org-chart icon.
- Fix (small): Drop the author label on the Coordinator's own page, and drop the page title when the list row is
  selected. The chip keeps the word, because it is a choice. Use one icon (see FIG-10).
- Severity: low

### LIN-12 Earlier tasks: an empty full page

- Screens: 28
- Problem: An empty project opens a full-width page with an 1100 px search field over the line "No earlier tasks in this
  project."
- Fix (small): Hide "Earlier tasks" until there is one. When shown, put the search inside the list's own column
  (or in the palette) at the centre column's width.
- Severity: low

## Figma - verdict

The kit has good primitives (capsule buttons, island panels, one accent), but many components exist two to four
times. Diffs, switches, tabs, selection, empty states and composers each look different from screen to screen, and
several screens style raw elements instead of using a kit component. The fastest gain is to make one component per
concept in `ui/src/kit` and delete the local copies.

### FIG-1 Four diff renderers for one change

- Screens: 13, 14, 18, 25
- Problem: The same `NOTES.md` change appears as a rounded pill line with "+Notes" and no gap (13, Changes
  summary). After Keep, a git-style hunk with "@@ -0,0 +1 @@", a "new" chip and square rows appears below the first
  one (14). In the request box it is plain mono "- teh / + the" with no colour (18). In the step row "+1 -0" is grey, but
  green/red in the side. Sources: `review/FilePane.svelte`, `viewers/PatchView.svelte`, `git/GitDiff.svelte`,
  `inbox/HunkDiff.svelte`.
- Fix (flow): A) One `kit/Diff` with two densities (compact for requests and summaries, full with line numbers
  for review). Every surface uses it with the same add/remove tokens (recommended). B) Keep two renderers
  (compact, full), share the tokens, and never show both at once as 14 does.
- Severity: high

### FIG-2 On/off settings: three controls, two sides

- Screens: 39, 41, 44, 47, 50 (light 39, 41)
- Problem: Switches sit at the right in General and Extras, but at the left in Access ("Levels in shop-app",
  "Saved answers in shop-app"). The global rule in `settings/Settings.svelte` uses `row-reverse` and assumes the
  switch comes first in the DOM, while `access/AccessPane.svelte` puts it after the text. "Indent with spaces" (47) is a
  checkbox among switches, and "Let my phones connect over this Wi-Fi" (50) is a lone checkbox. In light, an off
  switch has a dark knob on a dark track and reads as on.
- Fix (small): Add a `kit/Switch` and `kit/SettingRow` (label + line left, control right). Replace the global selector
  and the checkboxes. In light, the off state gets a light track and a mid-grey knob.
- Severity: high

### FIG-3 An unstyled field at the decision moment

- Screens: 06
- Problem: "Or answer in your words" is a square, grey-filled native input with a 1 px border and larger text,
  inside a card of rounded option rows. It uses `class="field"`, which `coordinator/Questions.svelte` never defines.
  Every other field (Search, Filter, the composer) is a pill or rounded field.
- Fix (small): Use the kit field token: 34 px height, the same radius as the option rows, surface-2, 14 px text, the
  accent ring on focus.
- Severity: high

### FIG-4 Selection looks different in every list

- Screens: 02, 05, 08, 13, 26, 34, 39 (light 08, 13)
- Problem: The selected Coordinator row has a 1 px accent outline, which looks like a focus ring. A selected task row
  has a left accent bar plus a fill. The Settings nav, the Skills list and the file tree use a fill only. In light (08, 13) the
  unselected Coordinator row is a raised white card, brighter than the selected task row, so it reads as the
  selected one.
- Fix (small): Use one `--sel` fill (plus the bar in the task list only, if kept) for every list, and the ring only for
  keyboard focus. The Coordinator row is flat like the other rows when it is not selected.
- Severity: high

### FIG-5 Two status vocabularies in one list

- Screens: 12, 17, 27
- Problem: The parent says "Ready for review" while its parts say "Ready", and "Kept" vs "Ready" vs "No changes"
  each sit in a different column position. `kit/status.ts` keeps both `STATUS_WORD` (old) and `WORD` (board), and
  rows pick from both.
- Fix (small): Use one `WORD` map for every row, header and toast, and delete `STATUS_WORD` once the old UI goes. Each
  state has one token pair (glyph + text colour) that every surface uses.
- Severity: medium

### FIG-6 Tabs and segmented controls stack up to three levels

- Screens: 19-26, 33, 34, 35
- Problem: In 26 the side panel stacks icon tabs (a label on the active tab only, so the widths jump), a Task/Project segmented control, a
  full-width Files/Search segmented control, then a "Files" heading, with a "Terminal" footer bar under it although a
  Terminal tab exists. Elsewhere, the Activity log uses plain text tabs (33), Skills and tools mixes filter pills with
  action pills in one row ("This project | Personal | New | Teach the project", 34), and This week puts Week/Month at
  the far right, 350 px past the content's edge (35).
- Fix (flow): A) Two components only: `Tabs` (place) and `Segmented` (filter), at most two levels per panel. The
  Files segment goes into the Files tab's own toolbar, and the Terminal footer goes (recommended). B) Keep the levels but
  give them one style and fixed tab widths (icon + label always).
- Severity: medium

### FIG-7 Empty states: six patterns

- Screens: 19, 20, 22, 23, 24, 28
- Problem: "No changes to review." is plain text (19). "This task has not changed any files yet." comes with an orphan file
  icon row and an "Open review" button floating at the panel's bottom right (20). "No dev server yet" is a bold heading
  with a primary pill (22). "iPhone 16 iOS 18.2 ... Start" has Start as bare text (23). A sentence comes with a chevron link
  (24). A full-width search sits over one line (28).
- Fix (small): Use one `EmptyState`: a single text-2 line, at most one secondary capsule button, the same 16 px inset.
  The primary fill is reserved for the view's one main action.
- Severity: medium

### FIG-8 Composers and messages in four shapes

- Screens: 02, 06, 11, 14, 27 (light 19)
- Problem: The Coordinator box is tall with a mode chip and a "Start" capsule. The task reply box is one line with slider and
  @ icons and a round arrow send. The answer field in 06 is a third shape. In messages, the user's text is a right pill,
  the Coordinator's brief to a part is a full-width tinted card, and Claude's text is plain. In light 19 the user bubble
  has an extra empty line of padding at the bottom.
- Fix (small): Make one `Composer` with a left slot (mode chip or tools) and one send control (a capsule with a label,
  or an icon, but the same everywhere). Show the Coordinator's brief as a bubble labelled "From the Coordinator". Fix the
  bubble's bottom padding.
- Severity: medium

### FIG-9 Two homes for the same panes

- Screens: 33-37, 36, 39-50
- Problem: Settings is a modal over a dimmed window, while Activity log, Skills and tools and This week are centre
  pages with a close X. Yet Settings links to both kinds: "Activity log" in Access > More, "Skills and tools - Open for
  this project" in Agents, and "Servers" opens as a sub-page inside the modal (36). The toast "1 approval waits" stays
  bright above the modal's scrim.
- Fix (flow): A) Settings becomes a centre page like the others (one panel model, the list stays visible, no scrim),
  and its links switch place in that model (recommended). B) Keep the modal, but open Activity log and Skills in the
  centre after closing it, and put toasts under the scrim.
- Severity: medium

### FIG-10 One concept, several icons

- Screens: 02, 03, 25, 26, 41
- Problem: The Coordinator has an org-chart icon in the list but a git-branch icon on the mode chip and in "How it
  runs", the same icon as the "main" branch in the top bar and the side panel. The file tree (26) uses multicolour file-type icons while
  everything else is monochrome. The access levels (41) show a radio and a near-identical shield for each option.
- Fix (small): One icon per concept: org-chart for the Coordinator everywhere, branch only for git. Use monochrome
  file icons (or low-chroma tints). Drop the icons in radio lists, since the radio is the marker.
- Severity: medium

### FIG-11 Disclosures and chevrons in four styles

- Screens: 12, 27, 36, 42, 49
- Problem: Disclosures use a chevron "›" ("Edited 1 file", 12), a tiny filled "▸" (the parts line, 27), the native "▶"
  of a `<details>` ("Details", 36) and a down-chevron at the far right ("3 checks passed", 49). In 42 the three single-row cards
  (Folders, What leaves this computer, Always asks) have dimmer chevrons than the "More" group below them.
- Fix (small): Use one `Disclosure` with the chevron icon at the leading edge, and one chevron colour token (text-3) on
  every link row.
- Severity: low

### FIG-12 Square focus box on page titles

- Screens: 33, 34, 35
- Problem: "Activity log", "Skills and tools" and "This week" open with a square 2 px box around the title (an `h2`
  with `tabindex="-1"` that gets focus for screen readers, `sheet/Sheet.svelte`, `shell/ListShell.svelte`). It is
  square while every other ring is rounded, and it looks like a stray selection.
- Fix (small): Keep the focus move. Give focusable headings the shared ring token (radius, 2 px offset) or show it
  only for `:focus-visible` from a key press.
- Severity: low
