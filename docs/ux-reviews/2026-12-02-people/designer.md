# Olena, the product designer: people round

Build: `main` 319269d, headless, Chromium 158.0.8127.36, 1440x900, 1280x800
and 1100x700, light and dark (`page.emulateMedia({ colorScheme })`), scripted
fake agent.
Scope: first screen, giving a task (Coordinator, One agent, In my folder),
requests (Allow, Deny, Deny and explain), following progress, review (Show
changes, Keep, Undo, Ask for changes, Discard), split task with parts, the
Coordinator page, the side (Changes, Files, Terminal, Preview, Activity; Side
and Full), Settings (General, Access, Agents, Extras, Devices), the palette,
coming back after a reload. Fixtures: `small`.

Eleven script runs; screenshots of the top findings are in
`/mnt/project-files/ovra/ux-people/designer/`.

## Summary

Olena could give a "tighten the pricing card" task, answer its requests and
keep the result. She never saw the result, though: every path to a picture
ends in a dev-server form that asks for a command and a port. Most of the
cost is in how the screens read, not in what they can do. A split task
speaks in internal words ("workers", "subtask") and says "In your folder"
while its parts work in copies. The same "3 to review" fact is said five
ways on one screen. A toast in the narrow list wraps to five lines and sits
over the list. Accent colour sometimes lands on the wrong action. Contrast
passed everywhere I measured (no text under 4.5:1 in either theme), the
decision bar has a clear primary, and dark mode is well made.

## Findings

### DES-1 major: No way to see the change; Preview leads to a developer form

- **Area:** ui/src/side, ui/src/servers, ui/src/browser
- **Steps:** 1. Start "Tighten the pricing card" as One agent, allow its write.
  2. Show changes, then the side's Preview tab (an icon with no label).
  3. Press "Set up a dev server". 4. Press "Set up a dev server" again.
- **Expected:** A designer wants to see the card before and after. She
  expects one press to see it, or a way to ask Claude to make it visible.
- **Actual:** Step 2 says "No dev server yet" with a teal "Set up a dev
  server". Step 3 quietly moves the side from Task to Project and shows a
  second empty state with different words ("No dev servers") and the same
  button again. Step 4 opens a form with Name, Command ("For example pnpm
  dev"), Folder, Port 5173 and "Saved to `.ovra/servers.json`, which
  sandboxed agents can't change". That is 3 presses to reach a form she
  cannot fill in. "Try it" exists (`browser/TryIt.svelte`), but it shows only
  when servers are already defined, so she never meets it
  (`des1-preview-dev-form.png`). The `small` fixture has no web app, so an
  empty preview is expected; the path to set one up is the problem.
- **Why it matters for Olena:** Her whole goal is to "see the result, keep it
  if it looks right". She can only keep it if she trusts a one-line diff.
- **Suggested fix (flow change):** (a) In Preview's empty state, offer "Ask
  Claude to set up the preview". This starts a task that writes the server
  definition, reviewed like any other change, and keeps the side on Task. Or
  (b) find the start script (`package.json` scripts, a `dev`/`start`
  target) and offer one "Preview with these changes" button in the decision
  bar beside Show changes. Either way, use one empty-state wording and never
  switch the scope without saying so.
- **Size:** flow change

### DES-2 major: A split task speaks in internal words and says "In your folder" while its parts work in copies

- **Area:** ui/src/centre (`TaskCentre.svelte`, the `info.mode === "direct"`
  chip), crates/core orchestration notice texts, ui/src/approvals
- **Steps:** 1. On the Coordinator page start "Tighten the spacing on the
  pricing card" the default way. 2. Open the task, then its part `lint`.
- **Expected:** The words from the glossary ("Claude", "part", "Separate
  copy"), and a location mark only where it is true.
- **Actual:**
  - The parent's header says "In your folder" in amber. The Coordinator page
    just told her that it starts tasks "in a separate copy", and each part
    works in a copy.
  - The parent's conversation reads "I will split this among three workers",
    "Started worker lint", "Workers docs and tests asked for review and ended
    its turn" and "3 parts changed NOTES.md. You can keep one version ·
    Worker lint asked…".
  - Inside a part: "Workers docs and tests of your task also changed
    NOTES.md. Leave these files to it unless your subtask needs them; the
    coordinator knows".
  - Each part's first message is signed "Coordinator", while the parent's
    replies are signed "Claude".
  - Other retired words: the request card's "Allow once" (retired in the
    glossary), and Settings > Extras "What each session ran with" (`session`
    is retired).
  - Screenshot: `des2-parent-in-your-folder-workers.png`.
- **Why it matters for Olena:** She notices "two names for one thing" at
  once. Seeing "worker", "subtask", "part" and "agent" for one idea on one
  screen makes her doubt she understands what is running where.
- **Suggested fix:** Hide the "In your folder" chip on a task that has parts
  (the lead's own mode is not the person's concern). Rewrite the
  orchestration notices with part names: "docs and tests are ready for
  review", "docs, tests and lint all changed NOTES.md; you can keep one".
  Rename "Allow once" to "Allow" and the Extras row to "What each task ran
  with". Add the request card and a split task's parent to the screens that
  `words.spec.ts` opens.
- **Size:** small fix

### DES-3 minor: One fact said five ways; the toast says "done" when the status says otherwise

- **Area:** ui/src/notify, ui/src/list, ui/src/centre, ui/src/coordinator
- **Steps:** 1. Start a Coordinator task. 2. When its parts are ready, look
  at the Coordinator page, then open the task.
- **Expected:** One count (the top bar's "Needs you · 3", per the glossary)
  and one status word.
- **Actual:**
  - On one screen: "Needs you · 3" (top bar), "3 parts ready" (list row),
    "Polish the pricing card: 3 changes to review" (toast), "These wait for
    you: Ready for review" (Coordinator page), and in the task "3 parts wait
    for review" (dock) and "Changes 3" (header).
  - For a single task the toast says "Tighten the pricing card is done: 1
    file changed" while the status reads "Ready for review". After a denied
    edit the toast says "… is done." while the status reads "No changes".
  - Before a reload the list heading still says "Needs you" above a single
    row that reads "No changes"; after the reload it says "Nothing needs
    you".
  - Screenshots: `07-coordinator-with-parts.png`, `des3-needs-you-truncated-and-toast.png`.
- **Why it matters for Olena:** She reads hierarchy first. Five counters of
  the same thing are five places her eye stops, and "done" next to "Ready
  for review" reads as a contradiction.
- **Suggested fix (flow change):** (a) Do not toast a task whose row is
  visible in the list. Its row already changed, and the top bar counts it.
  Or (b) keep the toast but use the board's status word ("Ready for review:
  Polish the pricing card") and no count. In both cases the parent's dock
  line becomes just the button ("Review docs"). Update the "Needs you"
  heading as soon as its last row stops waiting.
- **Size:** flow change

### DES-4 minor: Toasts wrap to five or six lines and cover the bottom of the list

- **Area:** ui/src/notify
- **Steps:** 1. Start any task with a title longer than four words. 2. Look
  at the bottom of the list at 1440x900, 1280x800 and 1100x700.
- **Expected:** A toast of one or two lines that leaves the list readable.
- **Actual:** The toast is as wide as the list column (about 270 px). With
  "Review" and the close button beside it, the text gets about 150 px: "Change
  the / pricing card / padding from / 24px to 16px / and the... needs you: /
  Edit README.md". At 1100x700 that is six lines, 170 px, a quarter of the
  list's height. It stayed on screen through the whole review in my walks
  (`des3-needs-you-truncated-and-toast.png`, `out-5/01-request-dark-1100.png`).
- **Why it matters for Olena:** Ragged six-line text in a floating box is the
  first thing she would call "not designed". It also hides the rows she
  needs.
- **Suggested fix:** Put the title on one line with an ellipsis, the status
  on a second line, and the action below the text instead of beside it. Or
  let the toast be wider than the list (min 320 px) and overlap the centre's
  empty left gutter.
- **Size:** small fix

### DES-5 minor: The accent sits on the wrong action

- **Area:** ui/src/review (`DecisionBar.svelte`), ui/src/side, ui/src/task
- **Steps:** 1. In a split task keep part `docs`. 2. Open part `tests` and
  press Discard. 3. In another task open the side's Preview. 4. Open the
  Model and effort button (the sliders icon).
- **Expected:** One accent per screen, on the action the person is deciding.
- **Actual:**
  - After step 2 the confirmation "Discard for good" and "Cancel" are 28 px
    text buttons in a line above the bar. Meanwhile a 38 px teal "Bring in
    project changes" stays the primary, an action Olena did not ask for and
    does not understand (still open, concept-c #2). "Show changes" was the
    primary until another part was kept (`des5-discard-confirm-accent.png`).
  - In step 3 "Set up a dev server" and "Keep changes" are both filled teal
    on one screen.
  - In step 4 three teal "Default"/"Auto" chips sit above a teal "Show
    changes".
  - On the Coordinator page the selected Coordinator row has a 1 px accent
    outline that looks like a focus ring, next to the focused box's ring.
- **Why it matters for Olena:** "Does the eye land on the primary action?"
  is her first check. Here it lands on a merge action during a delete
  question.
- **Suggested fix:**
  - While Discard asks, make the bar's other buttons quiet and give "Discard
    for good" the bar's size.
  - Keep "Show changes" or "Keep changes" as the primary. Move "Bring in
    project changes" to the More menu with one line of why.
  - Make empty-state buttons in the side secondary, and draw selected chips
    in the popover as a tinted fill, not solid accent.
  - Mark the selected row with background only.
- **Size:** small fix

### DES-6 minor: Two diff styles in one side; Files is a second review screen

- **Area:** ui/src/side, ui/src/inbox (`HunkDiff.svelte`), ui/src/viewers
  (`PatchView.svelte`)
- **Steps:** 1. Show changes on a ready task. 2. Switch the side from Changes
  to Files.
- **Expected:** One look for "what changed".
- **Actual:**
  - Changes draws a hunk as a rounded box with "+" inside the line. Its 3 px
    left border is clipped by the 8 px corner radius into a "(" shape (light
    and dark).
  - Files draws the same change flat, GitHub style, with `@@ -0,0 +1 @@`, a
    "new" pill and red/green counts. It lists NOTES.md twice (a "New" row,
    then a row with "Open the whole project") and ends with "Open review", a
    third name for Show changes (`des4-two-diff-styles-files.png`).
  - This is still open (concept-c #17, DEV-15).
- **Why it matters for Olena:** Two visual languages for one thing in one
  panel is exactly the inconsistency she reviews for in her own work.
- **Suggested fix (flow change):** (a) Files shows only the file list and
  opens a file in the same renderer as Changes. Or (b) Files shows the file
  as it is now (her view of "the result") and leaves diffs to Changes. Put
  the left border on an inner element, or drop the hunk radius on its line
  edge.
- **Size:** flow change

### DES-7 minor: "Changes" also means a git commit panel; Earlier tasks lists a task that still waits

- **Area:** ui/src/side, ui/src/git, ui/src/home (`Earlier.svelte`)
- **Steps:** 1. With a split task Ready for review, press "Earlier tasks" at
  the bottom of the list.
- **Expected:** Earlier tasks shows finished tasks. "Changes" means what an
  agent did.
- **Actual:**
  - The centre lists "Polish the pricing card · Ready for review", the task
    that sits under Needs you right above.
  - The side (still open from before) switches to the project. Its
    "Changes" tab is now a git panel: branch "main", "Ask agent", "2 changed
    files" (with red Rust icons that read as errors), "Describe your change"
    and "Commit 2 files" (`out-6/09-earlier.png`).
- **Why it matters for Olena:** She "never touches git from a terminal", and
  this puts a commit box in front of her under the same tab name she used
  for reviewing.
- **Suggested fix (flow change):** (a) Name the project-scope tab "Your
  files" (or "Uncommitted"), and show the commit box only after a press.
  Or (b) hide the git panel unless Settings turns it on. Keep tasks that
  still wait out of Earlier tasks.
- **Size:** flow change

### DES-8 minor: Truncation cuts off exactly the part that differs

- **Area:** ui/src/needs (`NeedsList.svelte`), ui/src/list (`Row.svelte`)
- **Steps:** 1. Start a Coordinator task whose parts are ready. 2. Open the
  top bar's "Needs you · 3".
- **Expected:** Three rows she can tell apart.
- **Actual:** "Polish the pricing card · Write the …", "Polish the pricing
  card · Write the t…", "Polish the pricing card · Write the l…". The shared
  task name takes the room, and the part (docs, tests, lint) is cut
  (`des3-needs-you-truncated-and-toast.png`). In the list, titles cut at "Tighten the
  spacing on the p…" while the status word below has room to spare.
- **Why it matters for Olena:** Text that breaks badly is on her checklist,
  and here it hides which item she is opening.
- **Suggested fix:** Lead with the part ("lint · Polish the pricing card"),
  or group the parts under one task heading in the popup. Let list titles
  wrap to two lines before cutting.
- **Size:** small fix

### DES-9 minor: Amber means five things; the status glyph and its word disagree in colour

- **Area:** ui/src/kit (`status.ts`, `StatusGlyph.svelte`), ui/src/centre,
  ui/src/shell/theme.css
- **Steps:** 1. Open a task that waits for a request, then one that is Ready
  for review, in both themes.
- **Expected:** One colour meaning "this waits for you", and a glyph in the
  same colour as its word.
- **Actual:**
  - On one screen amber is used for the "Needs you" heading, "Wants
    approval", "Ready for review", "In your folder" (a location, not a
    state), the request title "Wants to change a file" and the "No sandbox"
    banner.
  - "Ready for review" pairs an amber word with a filled teal check.
  - The kept part's "Kept" uses a grey outline check, nearly the same shape
    as the teal "Ready" check.
  - Screenshots: `out-4/01-request-light-1280.png`, `out-2/03-parent-task.png`.
- **Why it matters for Olena:** Colour is how she scans. When everything
  that is not black is amber, nothing stands out.
- **Suggested fix:** Draw "In your folder" in the neutral secondary colour
  with its folder icon. Colour the Ready glyph like its word (or make both
  teal and keep amber for "needs an answer"). Give Kept a distinct glyph.
- **Size:** small fix

### DES-10 polish: Controls of one row differ in height and shape; the theme cannot be chosen

- **Area:** ui/src/kit/buttons.css, ui/src/review, ui/src/side,
  ui/src/settings
- **Steps:** Measure buttons and fields on the task, side and Settings
  screens (`getBoundingClientRect`, computed radius).
- **Expected:** One height per row, one field shape for "a message to the
  agent".
- **Actual:**
  - Task header buttons are 34 px, the meta chips under them 28 px, the
    decision bar 38 px.
  - Side tabs are 28 px, while "Mark as read" beside them is 34 px.
  - The Discard confirmation's 28 px buttons sit above 38 px ones.
  - The conversation box is a pill (radius 999). "Ask for changes" is a
    small-radius textarea with a resize grip, and its placeholder carries a
    shortcut ("Shift+Enter for a new line").
  - In Settings, rows mix 28 px buttons ("Check again", "Set path…") with
    34 px selects.
  - The Access card's text is inset 8 px more than the other cards'.
  - "Light or dark: Follows your system" looks like a setting but cannot be
    changed. To check her work in both themes she has to change the OS.
- **Why it matters for Olena:** "Buttons of different heights in a row" is
  literally on her list.
- **Suggested fix:**
  - One height for buttons in the same row.
  - Make Ask for changes use the composer's field style.
  - Move the shortcut to the tooltip.
  - Give "Light or dark" a three-way choice (System, Light, Dark).
- **Size:** small fix

### DES-11 polish: The person's message bubble grows an empty line when the turn ends

- **Area:** ui/src/agents (`Transcript.svelte`, `.back`)
- **Steps:** 1. Start any task "In my folder". 2. Answer its requests until
  it finishes. 3. Compare the first message bubble before and after.
- **Expected:** The bubble keeps its height.
- **Actual:** It goes from 48 px to about 80 px with an empty band under the
  text (`des6-bubble-gap.png` vs `out-4/01-request-light-1280.png`).
  The cause is the "Go back to here" button inside the bubble: it is
  `opacity: 0` until hover but still takes its space.
- **Why it matters for Olena:** It reads as a layout bug, and the
  conversation jumps when the turn ends.
- **Suggested fix:** Place the button outside the bubble (below it, or
  absolutely positioned) or use `display: none` until hover/focus while
  keeping it reachable by Tab.
- **Size:** small fix

### DES-12 minor: The conversation says "Edited 1 file" before she allowed the edit

- **Area:** ui/src/agents (tool rows, `steps.ts`), ui/src/task
- **Steps:** 1. Start "In my folder". 2. Look at the conversation while the
  request "Wants to change a file: README.md" waits.
- **Expected:** "Wants to edit README.md" (or nothing) until she allows it.
- **Actual:** The step group reads "Edited 1 file, ran 1 command +1 −1" and
  lists "Edit README.md +1 −1" right above the request asking for permission
  to do it (`out-1/04-task-approval.png`).
- **Why it matters for Olena:** She follows progress by reading. Past tense
  above a "may I?" makes her think the change already happened and her
  answer does not matter.
- **Suggested fix:** Count only finished steps in the summary line, and draw
  the waiting step as "Wants to edit README.md" in the waiting colour until
  it is answered.
- **Size:** small fix

## What worked well

- The decision bar: a clear primary that steps from "Show changes" to "Keep
  changes" once the changes were seen, Discard set apart on the left in
  red, and a single line saying what Keep does.
- Dark mode is a real design, not an inverted one: the accent turns light
  cyan with dark text, and no text measured below 4.5:1 on any screen I
  walked, in either theme.
- The request card is calm and readable: what it wants, the file and the
  lines, then Deny and Allow. "Deny and explain…" turns into one field in
  place without moving the card.
- Full width for the side ("Expand the side") gives Changes a proper
  two-pane layout with "0 of 1 read" and a summary. That is the view she
  wants for reviewing.
- The "How it runs" menu has an icon, a name and one line per choice. It is
  the clearest picker in the app.
- The parts collapse to "3 parts ready" under their task on the Coordinator
  page, which keeps the list short.
