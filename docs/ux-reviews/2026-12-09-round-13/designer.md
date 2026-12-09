# Designer (Olena): round 13

Build: 919fa5d (dev), headless, Chromium 158.0.8127.88, 1440x900 (also 1024x700; list and rail crops at 2x).
Scope: items 1, 2, 3, 7 and 9 of the brief (agent tree in the task list, quiet marks on the side rail,
message actions capsule, time and editing your own message, Settings > Computer and the top bar's
computer word, Quick Look over the chat), light and dark (`page.emulateMedia`). Items 4 to 6, 8 and 10
were only glanced at. Fixtures: small.

## Summary

Olena could do everything she tried: fold a task's agents, open one beside, edit her own line, open a
picture from the chat and change the computer limits. What costs her most is a pane that looks
unfinished (Settings > Computer has plain browser number fields next to styled controls), Ovra's own
`<ovra-note>` tag showing up as a task's name after she edited a Coordinator line, and a video
link that opens as "Binary file ... not shown". The new list tree and the capsule look calm and line
up well. The small problems are about consistency: a fold arrow that points the other way from the
project fold, two drawings of the same agent tree, and an edit box that is spaced one way in the
Coordinator and another way in a task.

## Findings

### DES-1 major: Settings > Computer uses plain browser number fields next to styled controls

- **Area:** ui/src/computer (`ComputerPane.svelte`)
- **Screen / size:** Settings > General > Computer, 1440x900, light and dark.
- **Steps:** 1. Make the top bar say "Memory short" (I rewrote the `computer.load` frame). 2. Press it, then
  "Change limits…". Or open Settings > General > Computer directly.
- **Expected:** "Agents at once", "Builds at once" and "Simulators at once" look like the other
  number fields in Settings (Editor pane: `--ctl` height, `--s3` fill, no border, `--r-control` radius)
  and match the select and the segmented control in the same card.
- **Actual:** the three inputs have the browser's default look: square corners (`border-radius: 0`),
  a 2 px black inset border, 73x30 px, with the value against the left edge. In the same card the
  "Turn off idle simulators" select is 34 px with a 6 px radius and Level's segments are 28 px. That
  makes three control heights (28, 30, 34) in one card. In dark the fields turn light grey with dark
  text and the unchecked checkbox becomes a light square, the only light shapes in the dark sheet
  (`des-1-computer-number-fields.png`, and `07-settings-computer-dark` in my run).
- **Why it matters for Olena:** this pane looks unfinished, so she does not trust that it works.
- **Suggested fix:** give these inputs the style `EditorPane.svelte` already has
  (`input[type="number"] { height: var(--ctl); padding: 0 var(--sp-3); background: var(--s3); border: 0; border-radius: var(--r-control); width: 80px; font-variant-numeric: tabular-nums }`),
  better through one shared class in `ui/src/kit` so a third pane cannot miss it. Also use the
  checkbox style the other panes use.
- **Size:** small fix.

### DES-2 major: Editing a Coordinator line can put `<ovra-note>` in the list, the conversation and the review bar, and the old answer stays without a mark

- **Area:** crates/core (`orchestration/coordinator.rs`: an edit goes to the Coordinator as
  `<ovra-note>…</ovra-note>`; a task started from it takes its first line as the name) and
  ui/src/coordinator (`Page.svelte`)
- **Screen / size:** Coordinator page, 1440x900.
- **Steps:** 1. Send "What does this project do?"; the Coordinator answers. 2. Hover the line, press Edit
  (pencil), change it to "What does this project do, in one line?", press Enter.
- **Expected:** the line reads "· edited" and the answer under it is either replaced or marked as
  answering the earlier words. If a task starts from the edit, its name is in plain words.
- **Actual:** "now · edited" shows under the line. But a task named `<ovra-note>` appears in the list,
  as a "Started" row in the conversation and in the review bar ("<ovra-note> Ready for review").
  The old "Answer: What does this project do?" stays right under the new question, and nothing says it
  answered the earlier words (`des-2-ovra-note-title.png`). The daemon logged "the agent could not name
  the task", so the name fell back to the first line of the prompt. With the fake agent the
  Coordinator started a task from the note, and a real one may not. But the fallback name is Ovra's own
  wrapper tag, and that path is Ovra's.
- **Why it matters for Olena:** raw markup as a title, in three places, is the kind of glitch she
  screenshots and reports. The stale answer under her edited question reads as a wrong answer.
- **Suggested fix:** the task name fallback drops Ovra's wrappers (`<ovra-note>`,
  `<coordinator-message>`, as round 12 ADHD-3 did for `<untrusted>`) and uses the person's edited words.
  For the answer under an edited line, pick one: A, dim the earlier answer and add "answered the
  earlier words" to its time line ("17m ago · before your edit"); or B, fold the earlier answer under
  the new one once the new one arrives.
- **Size:** small fix (the name); flow change (the stale answer, A or B).

### DES-3 minor: A folded task's chevron points left, the opposite of the project fold, and looks like "Back"

- **Area:** ui/src/list (`Row.svelte`, `.fold { rotate: 90deg }`)
- **Screen / size:** task list, 1440x900 (2x crop).
- **Steps:** 1. Start "Split the portal work" from the Coordinator. 2. Open the task and press Left (or
  click the chevron at the row's end).
- **Expected:** a folded row's chevron points right (">"), as the project's own fold and "N done" do
  (`ProjectBlock.svelte`, `rotate(-90deg)`), and as folds do in Figma's layer panel and in Finder.
- **Actual:** folded, it points left ("<", `des-3-folded-chevron-points-left.png`). In this window "<"
  means Back: the task header's back arrow, Settings' "< General", and the Quick Look pager. Two folds
  in one list point in opposite directions when closed.
- **Why it matters for Olena:** an arrow pointing left at the end of a row reads as "go back", not
  "there is more here".
- **Suggested fix:** `.fold { rotate: -90deg }` in `Row.svelte`, the same as `ProjectBlock.svelte`.
- **Size:** small fix.

### DES-4 major: A video linked in the chat opens in Quick Look as "Binary file (application/octet-stream, 19 KB): not shown."

- **Area:** ui/src/viewers (`QuickLook.svelte`, `kind.ts`), with the link handlers in
  ui/src/coordinator/Page.svelte and ui/src/centre/TaskCentre.svelte
- **Screen / size:** Coordinator page, Quick Look, 1440x900, light and dark.
- **Steps:** 1. Put a 3 s mp4 at `assets/clip.mp4`. 2. Send "Is [the clip](assets/clip.mp4) right?" (the
  answer repeats the link). 3. Click "the clip".
- **Expected:** the clip plays over the chat, as the brief says Quick Look now does for videos.
- **Actual:** an 880x820 sheet with one grey line at the top: "Binary file (application/octet-stream,
  19 KB): not shown." The rest of the sheet is empty and the only way out is "Open beside"
  (`des-4-video-not-shown.png`). Only a video an agent named in a command plays (`peek.video`). A
  project file link to the same kind of file goes through `fs.read_file` and the binary branch.
- **Why it matters for Olena:** she checks motion work by watching it. A MIME type is a developer's
  error message, not a designed state.
- **Suggested fix:** pick one. A: a link to a file with a video extension opens `VideoView`
  (read the file the way `peek.video` already does). B: if a project video cannot play there, show a
  designed state: the file's name, its size, and one "Open in player" button through `Opener`, centred
  like the picture caption, with no MIME line.
- **Size:** flow change (A or B).

### DES-5 minor: Quick Look draws a picture in a fixed 880x820 checkerboard, inset differently from its header, and says its name twice

- **Area:** ui/src/viewers (`ImageView.svelte`, `QuickLook.svelte`)
- **Screen / size:** Quick Look over the Coordinator, 1440x900 and 1024x700.
- **Steps:** 1. Link `assets/logo.png` (1x1) and a 1600x900 png in a Coordinator line. 2. Open each.
- **Expected:** the sheet fits the picture (or the checkerboard sits only behind the picture's own
  box), the picture lines up with the header's 20 px inset, and the name is shown once.
- **Actual:** the sheet is always 880x820. The 1x1 logo is a 64 px square in the middle of a full
  checkerboard. The 1600x900 shot is 856x482 at x+12, so it starts 8 px left of the name above it
  (header text at x+20), with 130 px checkerboard bands above and below an opaque picture. Under each
  picture the caption repeats the header: "logo.png, 1 × 1 pixels, shown 64× larger" under "logo.png
  assets".
- **Why it matters for Olena:** a busy checkerboard around an opaque picture is noise. A 12 vs 20 px
  inset is the misalignment she notices first.
- **Suggested fix:** draw the checkerboard only behind the image element. Inset the image by the
  header's 20 px (`--pad-panel`). Let the caption give only what the header does not: "1600 × 900" or
  "1 × 1, shown 64× larger". Shrink the sheet to the picture when it is smaller than the window.
- **Size:** small fix.

### DES-6 minor: Editing your own line is spaced differently in the Coordinator and in a task, and the field has a square ring with no padding

- **Area:** ui/src/agents (`EditSent.svelte`), ui/src/coordinator (`Page.svelte`, `.you { white-space: pre-wrap }`)
- **Screen / size:** Coordinator page and a task page, 1440x900.
- **Steps:** 1. Hover your own line, press Edit, in the Coordinator. 2. Do the same in a task.
- **Expected:** one edit look everywhere: the same gap between the field and Cancel/Save, and a field
  whose focus ring follows the bubble's radius with room around the text.
- **Actual:** in the Coordinator the bubble grows from 221x50 to 653x107 px and leaves a 34 px gap
  between the field (y 174-198) and the buttons. In a task the same component leaves 10 px
  (`des-5-coordinator-edit-gap.png` against my run's `05-task-editing`). The Coordinator bubble's
  `pre-wrap` most likely renders the whitespace between the field and the buttons as an empty line.
  In both places the field shows a square 1 px dark ring tight around the text (0 px padding, 0
  radius) inside a 12 px-radius bubble.
- **Why it matters for Olena:** the same control with two rhythms, and a hard rectangle inside a soft
  bubble, is the inconsistency she is paid to catch.
- **Suggested fix:** `white-space: normal` on `.you.editing` (or wrap the edit in an element that
  resets it). Give `.edit-field` padding `var(--sp-2)`, `border-radius: var(--r-sm)` and the kit's
  focus ring instead of the square one.
- **Size:** small fix.

### DES-7 minor: The rail's marks use three different anchors, and the Terminal dot repeats the top bar's "1 running"

- **Area:** ui/src/side (`Side.svelte`, marks CSS around lines 1119-1150)
- **Screen / size:** side rail, 1440x900 (2x crop), light and dark.
- **Steps:** 1. Leave a merge stopped half-way in the project (conflict in README.md). 2. Run `sleep 120`
  in Terminal and switch to Files. 3. Open a task whose part waits.
- **Expected:** one place for a mark on every tab, clear of the icon, and each thing said once.
- **Actual:** the warm dot (Git: merge stopped; Agents: one waits) is 7 px at dx 36 / dy 4 of the
  58 px tab, and it overlaps the 18 px icon's top-right by 2 px (it touches the Git icon's node). The
  Agents count pill sits at another offset (top 1, right 6). The live dot is 4 px, outside the tab at
  x 1428 (the tab ends at 1429), 11 px from the window edge, beside the icon's middle. At the same time
  the top bar says "1 running" for the same terminal command. The Git dot and the Agents dot look the
  same, though one is a stopped merge and the other is a waiting agent.
- **Why it matters for Olena:** three positions for one kind of mark, and a dot that touches its icon,
  make the rail look uneven. The repeat breaks "say each thing once".
- **Suggested fix:** put the warm dot and the count at one corner (right 8 px, top 4 px, at least 2 px
  clear of the icon). Keep the live dot, but drop either it or the top bar's "1 running" for the
  person's own terminal command.
- **Size:** small fix.

### DES-8 minor: The same agents are drawn as two different trees in one window

- **Area:** ui/src/list (`AgentRows.svelte`) and ui/src/agents (`Transcript.svelte`, the "started" list),
  ui/src/coordinator (`Page.svelte`)
- **Screen / size:** task "Write the notes", 1440x900.
- **Steps:** 1. Start "Write the notes" from the Coordinator. 2. Open the task. Compare the list's branch
  with the "Started" rows in the conversation.
- **Expected:** one drawing of "a task's agents".
- **Actual:** in the list, straight ticks off a stem, the state glyph before the name, 13 px grey
  names, glyph 12 px. In the conversation (and the Coordinator's task lines), a curved elbow, the glyph
  after the name, 15 px names (`05-agent-beside` in my run shows both side by side).
- **Why it matters for Olena:** two looks for one object make her wonder whether these are the same
  agents.
- **Suggested fix:** pick one. A: the conversation's "Started" list uses the list's drawing (glyph
  first, straight tick). B: the list uses the elbow too, and the glyph stays before the name in both.
- **Size:** flow change (A or B).

### DES-9 polish: Computer word and popover: font size, button alignment and two labels that read as missing a word

- **Area:** ui/src/computer (`ComputerWord.svelte`, `ComputerPane.svelte`)
- **Screen / size:** top bar and its popover, Settings > Computer, 1440x900.
- **Steps:** 1. Make the top bar say "Memory short" and press it. 2. Open Change limits.
- **Expected:** the word matches its neighbours in the top bar, the popover's buttons line up with its
  labels, and the labels read as sentences.
- **Actual:** "Memory short" is 13 px while the branch and change count beside it are 14 px. In the
  popover the labels start at x 397, but the text of "Turn off idle simulators" and "Change limits…"
  starts at x 410 (button padding), so the column steps in by 13 px. "Turn off idle simulators agents
  started" and "Simulators agents reuse" read as if a word were missing.
- **Suggested fix:** use the top bar's 14 px. Pull the quiet buttons out by their padding
  (`margin-inline-start: calc(-1 * var(--sp-3))`) so their text lines up with the labels. Reword to
  "Turn off idle simulators that agents started" and "Simulators that agents reuse".
- **Size:** small fix.

### DES-10 polish: The message capsule almost disappears in dark, and its buttons change places between messages

- **Area:** ui/src/agents (`MessageBar.svelte`)
- **Screen / size:** task and Coordinator pages, 1440x900, dark.
- **Steps:** 1. In dark, hover an agent's message, then your own.
- **Expected:** the capsule reads as a small solid surface, and each action keeps its place.
- **Actual:** in dark the capsule fill rgb(32,31,29) sits on rgb(27,26,24), about 1.06:1, and its edge
  is about 1.4:1, so the icons seem to float. In light it reads well. On others' messages the order is
  React, Reply, Copy. On your own it is Reply, Copy, Edit, so Reply and Copy move 30 px between the
  two.
- **Suggested fix:** in dark use `--s3` for the capsule fill (or the popover surface). Keep the slots
  fixed from the right edge (Copy always last, Edit before it on your own lines) so the pointer finds
  Copy in one place.
- **Size:** small fix.

## Not checked, and why

- "+N more" / "Show less" for finished agents: with the fake agent I could not get finished parts.
  `agents.stop` on idle parts left them "Ready for review". Their CSS (caption size, 24 px rows, names
  lined up past the glyph) reads right in the source.
- Paging pictures and videos in Quick Look: no fake recipe has an agent read a picture or name a
  video, so I only opened project files from links.
- The computer word appears only under real pressure. I rewrote the `computer.load` frame to
  `memory_short` with two waiting agents.
- Items 4, 5, 6, 8 and 10: only a glance at the question cards. Skip sits quietly at the card's top
  right, in line with the answers' right edge (x 1203).

## What worked well

- The agent branch hangs exactly from the task glyph's centre (stem at x 35, glyph 28 to 42). Rows keep
  a steady rhythm: 32 px task rows, 28 px agent rows, 2 px between them and 6 px after a branch. The
  40-character part names cut off cleanly at the row's edge in both schemes.
- Left folds the open task's agents and keeps focus on its row. The open-beside agent gets an outline
  and a side icon, not the centre's fill, so "beside" and "in the middle" look different.
- The capsule's top half sits in the gap between messages and never covered a neighbour's words in my
  runs. "now · edited" lines up with the bubble's right edge.
- The Quick Look header is clean: bold name, grey folder, one secondary button and Close. A 1600x900
  picture fits at 856x482, also at 1024x700.
- Settings > Agents and the question cards keep one control height (28 px buttons, 34 px selects).
