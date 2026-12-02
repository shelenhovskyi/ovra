# Oleh (blind screen reader user): people round

Build: `main` at b2c6fab (the prepared `ui/dist` and `target/debug` build),
headless, Chromium 158.0.8127.36, 1440x900, fake agent.
Scope: first screen, giving a task, requests (Allow, Deny and explain, Always
allow), following progress, review of a split task (Show changes, Keep, Undo,
Ask for changes, Discard), the Coordinator page, the side (Changes, Terminal,
Side/Half), Settings, the palette, coming back after a reload.
Fixtures: `small` (seeded).

Method: keyboard only (focus plus Enter, no clicks). Each script logged every
text change in live regions (`aria-live`, `role=status|alert|log`; the
transcript is `aria-live="off"` and was ignored), `document.activeElement`
after each action, `ariaSnapshot()` of each screen, the visible headings and
landmarks, duplicate or empty control names and Tab walks. Scripts and logs:
`/tmp/claude-0/ux-screen-reader/` (scratch). Screenshots of the top findings:
`/mnt/project-files/ovra/ux-people/screen-reader/`.

## Summary

Oleh can do the whole job without sighted help: open the project, start a
task, answer a request, show the changes, keep them and undo. The landmarks
are named, every control has a name, the review diff reads well ("added line
1: …"), and Discard and Undo now speak. What costs him most is the moment
he acts on something that waits for him:

- Next (Alt+J) on a part's review puts the focus on the parent's row, so two
  different parts sound the same.
- The "Always allow" opt-in puts the focus on its yes and never reads the
  risk.
- A request read from the keyboard says "Wants to change a file" but not
  which file or what changes, and its diff depends on "-" and "+" glyphs a
  screen reader may not speak.
- One action still sets off three to six announcements.

## Findings

### SR-1 major: Next (Alt+J) to a part's review focuses the parent's row; each part sounds the same

- **Area:** ui/src/needs (`walk.svelte.ts`, `data-need-lead`), ui/src/list, ui/src/centre
- **Steps:** 1. Start "Tidy the project: docs, tests and lint" from the
  Coordinator box (default way). Its three parts become Ready. 2. Press Alt+J.
  3. Press Alt+J again.
- **Expected:** The focus lands on the thing he must decide: the part's row
  or its decision bar. He hears what it is, for example "docs, part of Tidy
  the project, Ready for review".
- **Actual:** Both presses put the focus on the parent's row, so the screen
  reader says "Tidy the project: docs, tests and lint Ready for review,
  button" both times. The centre switched from "Write the docs notes." to
  "Write the tests notes.", but nothing he hears tells him so. The opened
  part's heading is the part's prompt ("Write the docs notes."), and the page
  does not say it is the part "docs" of "Tidy the project…". Screenshots:
  `sr1-altj-focus-on-parent-row.png` (focus ring on the parent's row while
  the "docs" part is open), `sr1-altj-second-part-same-focus.png`. Log:
  `FOCUS after Alt+J 2: button "Tidy the project: docs, tests and lint Ready
  for review"`.
- **Why it matters for Oleh:** Alt+J is the one fast way for him to reach
  what waits. When it sounds the same each time, he thinks the key did
  nothing, or that he is still on the same item, and presses Keep on a part
  he never heard named.
- **Suggested fix:** For a review entry of a part, put `data-need` on the
  part's row or the decision bar's first button (Show changes), not
  `data-need-lead` on the parent's card. Give the part's region an
  accessible name that includes the part and its task ("docs · Tidy the
  project: …"); the visible heading can stay as it is.
- **Size:** small fix

### SR-2 major: "Always allow" moves the focus to the opt-in's yes; the risk sentence is never read

- **Area:** ui/src/approvals (`ApprovalBox.svelte`, `askOptIn`; security code, reviewer needed)
- **Steps:** 1. Start "Fix the typo in the readme" In my folder. 2. Alt+J to
  the request. 3. Tab to "Always allow README.md in this project", Enter.
- **Expected:** He hears the risk first ("Nothing contains it on this
  computer. Saved answers also let this project's other auto and folder
  rules count here, for every task, without asking."), and the focus is on
  the box or the risk text, not on the button that turns saved answers on.
- **Actual:** The focus goes straight to "Turn on saved answers on this
  computer and allow", which is `aria-disabled` for about 600 ms. Nothing
  reaches a live region (`LIVE after always allow: 0`). The risk paragraph
  is not linked to the button (`aria-describedby` is null), so all he hears
  is the button's name and "unavailable". A second Enter a moment later
  turns saved answers on for the whole project. Screenshot:
  `sr2-optin-focus-on-yes.png`. The concept-c fix (SEC-2, "the risk box takes
  the focus, not its yes") does not hold on this path: still open
  (concept-c #7).
- **Why it matters for Oleh:** He agrees to a project-wide loosening without
  ever hearing it. This is the one place where the app must make sure he
  heard the words.
- **Suggested fix:** Focus the risk paragraph (`tabindex="-1"`) or the box,
  and give the yes `aria-describedby` that points at the risk paragraph.
  Alternatively, keep the focus on "Always allow" and `announce()` the
  risk sentence.
- **Size:** small fix

### SR-3 major: A request does not say what it wants when he reaches it, and its diff depends on "-" and "+"

- **Area:** ui/src/approvals (`ApprovalBox.svelte`)
- **Steps:** 1. Start "Fix the typo in the readme" In my folder. 2. Alt+J
  (focus on the request). 3. Tab through it.
- **Expected:** On focus he hears what is asked, where and on what: "Wants
  to change a file in your folder demo-app: README.md". The change itself
  reads with words, as the review diff does ("removed line 3: teh, added
  line 3: the").
- **Actual:** The focused group says only "Approval: Wants to change a file".
  The first Tab stop is "Deny and explain…", before the content. The second
  is a `<pre tabindex="0" aria-label="What it wants to do">`, whose label
  replaces its text on focus, so he hears "What it wants to do" and not the
  change. The change is the raw text `README.md / - teh / + the`. With NVDA's
  default punctuation level, "-" is not spoken, so he may hear "teh the"
  without knowing which line goes and which comes. The review tab does
  better: it has hidden "added line 1:" prefixes. The request has no heading,
  so H skips it (headings on that screen: "Ovra", "Needs you", the task
  name). Screenshot: `sr3-request-box.png`.
- **Why it matters for Oleh:** He has to say yes or no to a change he could
  not hear clearly. Sighted users get the colours and the line layout at a
  glance.
- **Suggested fix:** Add `aria-describedby` on the group that points at its
  "where" line and file. Render the request's diff lines with the review's
  visually hidden "removed:" / "added:" prefixes. Drop the `aria-label` on
  the `<pre>` (use `aria-labelledby` on a wrapper, so the text is still read).
  Add a visually hidden `h3` with the request's title.
- **Size:** small fix

### SR-4 major: One action still gives three to six announcements (still open, concept-c #12)

- **Area:** ui/src/notify, ui/src/coordinator, ui/src/shell (the "Needs you: N" announcement)
- **Steps and what was announced (polite unless marked):**
  1. Allow a request in the open task: "Allowed once." → "Claude: Done." →
     "Fix the typo in the readme is done." → "Nothing needs you."
  2. Start a Coordinator task: the Coordinator log adds "You: …",
     "Thinking…", "Started "the task". Open" (the placeholder name, replaced
     a moment later by the real one), "These wait for you: …" → a toast
     "…: 3 changes to review" → "Needs you: 3."
  3. Keep a part: "Kept. Undo is beside "Kept" at the top." → the toast
     "Tidy the project…: 2 changes to review" (again after each Keep).
  4. A reply in a folder task that ends with nothing to review: "Claude:
     Checking the status." → "Fix the typo in the readme is done." This is
     the second "is done" for the same task, while he is in it.
- **Expected:** One sentence per action that says the result, and nothing
  about the task he is already in that he just heard in another way.
- **Actual:** As above. The parts are polite, so each new message cuts off
  the one before, and he mostly hears the last one ("Nothing needs you").
  The useful one ("Allowed once") is cut off.
- **Why it matters for Oleh:** "Too many announcements are as bad as none."
  After every Allow or Keep he has to stop and read the page back to find
  out what happened.
- **Suggested fix (flow change, needs a policy):**
  (a) One announcer queue: messages from the same action within ~500 ms
  merge into one sentence ("Allowed. Claude is done. Nothing else needs
  you.").
  (b) No toast and no count announcement for the task that has the focus or
  is open in the centre. Its own result line already speaks.
  Either way, the Coordinator log should not speak "Thinking…" or the
  placeholder "Started "the task"".
- **Size:** flow change

### SR-5 minor: The task list has no list structure; parts do not say whose parts they are

- **Area:** ui/src/list (`List.svelte`, `Row.svelte`)
- **Steps:** 1. Start the three-part task. 2. Open it, then walk the "Tasks"
  navigation in browse mode or with Tab.
- **Expected:** A list (or tree) with a count, the parts nested under their
  task. The "3 parts ready" control says it expands, and does that.
- **Actual:** The navigation is a flat run of buttons: "Coordinator", the
  "Needs you" heading, "Tidy the project… Ready for review", "docs Ready",
  "tests Ready", "lint Ready", "Earlier tasks". Nothing says "docs" belongs
  to the task above it. "3 parts ready" has no `aria-expanded`. Enter on it
  opens the parent task, moves the focus to the parent's heading and only
  then unfolds the parts, so the focus leaves the list he was exploring.
- **Why it matters for Oleh:** With two split tasks he cannot tell which
  "docs Ready" belongs to which task, and he cannot jump past a task's parts.
- **Suggested fix:** `role="list"`/`listitem`, with a nested list for parts
  (or a tree with `aria-level`). Give part rows a name like "docs, part of
  Tidy the project, Ready". Give the fold row `aria-expanded`, and leave the
  focus on it when it unfolds.
- **Size:** small fix

### SR-6 minor: "How it runs" items are menu radio items, but arrows do nothing and there is no menu

- **Area:** ui/src/coordinator (the "How it runs" popover)
- **Steps:** 1. Focus "How it runs: Coordinator", Enter. 2. Press ArrowDown
  twice.
- **Expected:** `menuitemradio` inside a `menu`: arrows move between the four
  ways, and the screen reader says "2 of 4".
- **Actual:** The focus goes to the first item (good). ArrowDown does
  nothing (`FOCUS after arrowdown2: "Coordinator Splits it among agents"`).
  The items' parent is a plain `div`, so there is no menu and no position.
  Only Tab moves. Enter, Space and Escape work, and the focus comes back to
  the button, which now says "How it runs: In my folder" (good).
- **Why it matters for Oleh:** The role tells his screen reader to use
  arrows. When they do nothing, he thinks the menu has one item.
- **Suggested fix:** `role="menu"` with an `aria-label` on the container,
  ArrowUp/ArrowDown/Home/End with a roving tabindex (the list already has
  this pattern). Or make it a `radiogroup` of radios.
- **Size:** small fix

### SR-7 minor: What waits for him has no heading; Enter on a row leaves the focus in the list

- **Area:** ui/src/centre, ui/src/approvals, ui/src/review (`DecisionBar.svelte`), ui/src/list
- **Steps:** 1. Open a task that wants approval by Enter on its row. 2. Press
  H to go to the next heading, or Tab to the request.
- **Expected:** A heading such as "Wants to change a file" or "Your decision"
  that H reaches, or Enter on a row that waits for him moves the focus to
  the request or the decision bar.
- **Actual:** The focus stays on the row. The headings are "Ovra", "Needs
  you" and the task's name, then (with the side open) "What was done",
  "Checked" and the file names in the side, so H jumps past the request and
  the decision bar into the side. By Tab, the request's "Deny and explain…"
  is 12 stops from the row (Earlier tasks, the resize handle, Stop, More,
  Activity, Model, the access chip, the transcript and three folded
  summaries). Alt+J is the way in (it works well for requests), but nothing
  says so on the page or in the row. Partly still open (concept-c #6).
- **Why it matters for Oleh:** He finds his way by headings. The one part of
  the screen he must act on is the one part he cannot jump to.
- **Suggested fix:** Add a visually hidden `h3` in the request box (its title)
  and in the decision bar ("Decide on these changes"). Enter on a row whose
  task waits for him moves the focus to its `data-need` element, as Alt+J
  does.
- **Size:** small fix

### SR-8 minor: After Undo the focus lands on Discard

- **Area:** ui/src/review (`UndoDecision.svelte`)
- **Steps:** 1. Open part "docs", Show changes, Keep changes (Enter). The
  focus goes to "Kept. Undo is beside "Kept" at the top.", which is good.
  2. Shift+Tab to Undo, Enter.
- **Expected:** The focus on Show changes or Keep changes, the safe or
  primary button.
- **Actual:** "Undone. The changes wait for your decision again." is spoken
  (fixed since concept-c A11Y-2), but the focus is on "Discard", while it is
  still `aria-disabled` (`FOCUS after undo: button "Discard"
  aria-disabled`). Screenshot: `sr4-undo-focus-on-discard.png`.
- **Why it matters for Oleh:** The first thing he hears after taking a
  decision back is the destructive button. One more Enter after it arms
  opens "Discard for good".
- **Suggested fix:** Focus the bar's primary button (Keep changes, or Show
  changes while that is the primary).
- **Size:** small fix

### SR-9 minor: After "Ask for changes" the bar says "Keep anyway" and "Bring in project changes" with no reason (still open, concept-c #2)

- **Area:** ui/src/review, ui/src/centre
- **Steps:** 1. Keep part "docs". 2. Open "tests", Ask for changes, type
  "Say what the tests cover.", Ctrl+Enter.
- **Expected:** One sentence that says why the buttons changed (another part
  that was kept also changed NOTES.md).
- **Actual:** "Sent to the agent." is spoken and focused (good). The bar
  then reads "Discard, More, Keep anyway, Ask for changes, Bring in project
  changes", and the status is still "Ready for review". The reason sits only
  in the parent's transcript ("3 parts changed NOTES.md. You can keep one
  version").
- **Why it matters for Oleh:** "Keep anyway" implies a warning he never
  heard. He has to go to the parent task to find it.
- **Suggested fix:** Put the conflict sentence in the decision bar's line
  ("NOTES.md was also changed by docs, which you kept") and link it to "Keep
  anyway" with `aria-describedby`.
- **Size:** small fix

### SR-10 polish: Toasts read their button text as part of the message

- **Area:** ui/src/notify (`Notifications.svelte`)
- **Steps:** Start a task while the toast stack is visible (not covered).
- **Expected:** "Fix the typo in the readme needs you: Edit README.md."
- **Actual:** The visible toast is itself the live region, so the button
  text is read along with the message: "Fix the typo in the readme needs
  you: Edit README.md Show" (assertive) and "Tidy the project…: 3 changes
  to review Review". When the stack is covered, the hidden `toasts-said` and
  `approvals-said` regions already say it without the button.
- **Suggested fix:** Always speak through the hidden regions, and set
  `aria-live="off"` on the visible stack.
- **Size:** small fix

### SR-11 polish: Names that repeat or read oddly

- **Area:** ui/src/review, ui/src/agents (`Transcript.svelte`), ui/src/git
- **Actual:**
  - In a part that waits for review there are two "More" buttons (the task
    header and the decision bar), and two controls named "Changes 1" (the
    header button and the side tab).
  - The transcript's group lines start with a glyph that is read as "black
    right-pointing small triangle": "▸ 3 parts changed NOTES.md. You can
    keep one version · Parts tests and lint asked for review and ended its
    turn". The same line uses "asked for review", a retired word.
  - The project's changed files read "main.rs src , modified" (a space
    before the comma).
- **Expected:** Every button name is unique on a screen ("More about this
  task", "More decisions"). Glyphs are `aria-hidden`. Names read as one
  sentence.
- **Suggested fix:** Give the two "More" buttons distinct `aria-label`s, put
  "▸" in an `aria-hidden` span and say "ready for review", and join the file
  name parts without the stray space.
- **Size:** small fix

### SR-12 polish: The palette says "N results" at every keystroke; the terminal re-reads its prompt on resize

- **Area:** ui/src/palette, ui/src/terminal
- **Steps:** 1. Ctrl+K, type "keep". 2. Open the terminal (Ctrl+`), turn on
  "Screen reader", then Expand the side.
- **Actual:** Typing "keep" gives five status messages ("2 results", "16
  results", "9 results", "4 results", "3 results"). The palette finds
  "Editor Keep tab" but no "Keep changes" (concept-c #14, still open).
  After Expand the side, the terminal's assertive region speaks the prompt
  again ("root@vm:/tmp/…/demo-a pp#", broken in the middle).
- **Suggested fix:** Debounce the result count (~400 ms after the last key).
  Do not re-announce terminal rows that only reflowed after a resize.
- **Size:** small fix

## What worked well

- The first screen focuses the recent project. Opening it puts the focus in
  "Tell the Coordinator what to do". After a reload he lands there again and
  hears "Needs you: 3", a good start after a break.
- The landmarks are named and few: banner, navigation "Tasks", main "Task" /
  "Coordinator", complementary "What this task touches" with a "Side"
  tablist. No control without a name on any screen I checked.
- Alt+J on a request focuses the request itself. "Deny and explain…" puts the
  focus in a labelled field ("Why not: sent to the agent with the Deny"),
  and Escape returns to the request. After Allow, the focus moves to "Message
  to Claude".
- The review diff reads well. Hidden "added line 1:" prefixes, line buttons
  out of the Tab order, and "What was done" / "Checked" / file name headings.
  Keep before Show changes says "Look at the changes first: they are open
  now." and focuses the Changes tab.
- Discard's question is spoken and takes the focus; Keep and Ask for changes
  put the focus on their result line (concept-c A11Y-1 and A11Y-2 fixed,
  apart from SR-8).
- The transcript is a non-live log with a single "Claude: …" line spoken, so
  tool output does not flood him.
- The terminal has a "Screen reader" switch (`aria-pressed`) that says what
  it does, plus a standing hint "Shift+Tab leaves the terminal". With it
  on, command output is read.
- Settings is a real modal dialog with a "Settings panes" navigation and
  labelled fields, and Escape returns the focus to where it was.
