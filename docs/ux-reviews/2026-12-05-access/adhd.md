# Marta, the developer with ADHD: access round "people with different needs"

Build: e988bd8, headless, Chromium 158.0.8127.88, 1440x900 (one walk at
1024x700). Scope: the main job (tell the Coordinator a task, follow it,
answer questions and settings cards, keep or discard, come back after a
break), with focus on distraction (motion, badges, toasts), memory load after
a break, interruptions in the middle of a step, how fast "what needs me" is
found, and drafts. Fixtures: `small`, scripted fake agent ("Plan and add Sign
in with Apple", "Fix the typo in the README", "Tidy up the CSS of the
header", "Add sign in with Google/GitHub ...", "Update the changelog"). Ten
walks. Screenshots: `/mnt/project-files/ovra/ux-access-2026-12-05/adhd/`.

## Summary

Marta can hand off four tasks, leave, reload and find what needs her: the
Coordinator page opens with the waits listed and focus in her box, the
recommended answer is pre-picked, and two Shift+Tab presses reach "Send 1
answer". The screen is calm: every animation stops within about 2 s once
agents stop working, rows held their place while she typed, and her drafts
in the Coordinator box, the task box and the quick box now survive a reload.
The costly problems are at the moment she acts fast or gets pulled away: two
Enter presses discard a whole split task for good, a written answer on the
Coordinator page is lost when she glances at another task, a "1 new reply"
badge lights up for her own decisions, and the page jumps after she presses
Apply.

## Findings

### ADHD-1 major: Discard asks "Are you sure?" and then puts focus on "Discard for good"; Enter, Enter loses three parts with no Undo

- **Area:** ui/src/review (DecisionBar.svelte, `discard()` around lines 252-262), crates/worktree
- **Steps:** 1. Send "Tidy up the CSS of the header" (the fake splits it into
  three parts: docs, tests, lint). 2. Open the task. 3. Focus the "..." next
  to Ask for changes, press Enter, then press Enter on Discard. 4. Press
  Enter again, as a fast person does after "Discard".
- **Expected:** Discard acts at once and offers Undo for a while ("Discarded.
  Undo"), as Keep does. If a question must stay, the default action is the
  safe one.
- **Actual:** Discard shows "Discard removes the changes from its copy. This
  cannot be undone. [Discard for good] Cancel" and moves the focus to
  "Discard for good" (`adhd-1-discard-for-good-has-focus.png`, log: `focus
  after discard: BUTTON "Discard for good"`). The second Enter discards all
  three parts at once (3 `review.reject` frames; the task says "Discarded",
  "You discarded docs, tests and lint"). There is no Undo anywhere.
- **Why it matters for Marta:** She hates "Are you sure?" and acts at once,
  so the question is both friction and no protection: her hand is already on
  Enter. One habitual double press throws away an agent's whole work.
- **Suggested fix:** A: keep a snapshot of each part's copy (the worktree
  crate already snapshots) for some minutes or until the next Keep, make
  Discard immediate, and show "Discarded. Undo" in the bar's result line.
  B (smaller): put the focus on Cancel, and arm "Discard for good" with the
  same short delay that Apply and Allow already use, so a held or repeated
  Enter cannot reach it. Related to concept-c ADHD-9 (2026-12-02), still
  open for split tasks.
- **WCAG:** 3.3.4 Error Prevention (deleting data the user controls)
- **Size:** flow change (A); small fix (B)

### ADHD-2 major: A written answer on the Coordinator page is lost when she looks at another task and comes back

- **Area:** ui/src/coordinator (WaitRow.svelte, Questions.svelte), ui/src/approvals (ApprovalBox `note`)
- **Steps:** 1. Start "Plan and add Sign in with Apple" and "Fix the typo in
  the README". 2. On the Coordinator page open the row "Network: allow
  appleid.apple.com". 3. Type "only while testing, then remove it" into
  "Answer in your words" (the button now says "Send 2 answers"). 4. Get
  pulled away: click "Fix the typo in the README" in the list. 5. Click
  Coordinator.
- **Expected:** The row is still open with her text, or closed with "Draft
  kept", and the button still says "Send 2 answers", as the Coordinator box,
  the task box and the task page's "Other" answer all keep their text.
- **Actual:** The row is closed, the text is gone and the button is back to
  "Send 1 answer" (`adhd-2-answer-typed.png`, `adhd-2-answer-gone.png`; log:
  `inputs after coming back: ["Tell the Coordinator what to do=\"\"", ...]`).
  The same kind of answer typed on the task page ("Other") survives switching
  tasks and the quick box (log: `Answer in your words="Website first, app next
  month"`).
- **Why it matters for Marta:** Switching away mid-sentence is her most
  common move. Three boxes keep text and this one does not, so she cannot
  trust any of them and retypes or gives up on the nuance.
- **Suggested fix:** Keep the written answer per need id in the same store as
  the Coordinator draft (`coordinator/thread.svelte.ts` drafts, cleared on
  send), reopen the row with it, and count it in "Send N answers".
- **WCAG:** 2.2.6 Timeouts (AAA, data lost after leaving), no AA criterion
- **Size:** small fix

### ADHD-3 major: "1 new reply" lights up on the Coordinator row for her own decisions, and opening it shows nothing new

- **Area:** crates/core/src/orchestration/coordinator.rs (`Log::unread`, line ~125), ui/src/coordinator/thread.svelte.ts (`rowStatus`)
- **Steps:** 1. Send "Fix the typo in the README" and "Tidy up the CSS of the
  header". 2. Open "Fix the typo", Show changes until Keep shows, press
  Keep all 3. 3. Look at the Coordinator row in the list. 4. Open it.
- **Expected:** The Coordinator row stays quiet: she made the decision, the
  task row already says Kept. The accent "new reply" means the Coordinator
  said something she should read.
- **Actual:** Right after her Keep the row says "1 new reply" in the accent
  colour (`adhd-3-new-reply-after-own-keep.png`). The log shows a
  `coordinator.message` of kind `report` with `"state":"done",
  "decided":"approved"` for the task she just kept. On the Coordinator page
  nothing new is said: the report shows only as a changed glyph on the
  "Started a task" line. The same badge appeared for the "ready for review"
  report, which the Needs you list and the title bar already say (three
  places for one fact).
- **Why it matters for Marta:** An accent badge pulls her eye every time. She
  opens it, finds nothing, and the next time she ignores it, including the
  time the Coordinator really asks something.
- **Suggested fix:** Count as unread only entries that say something new to
  her: the Coordinator's text answers and reports about outcomes she did not
  cause and that are not already a row in Needs you. Reports of her own
  Keep/Discard never count.
- **Size:** small fix

### ADHD-4 minor: After Apply on the Coordinator page the conversation jumps; coming back from a task it opens at the wrong place

- **Area:** ui/src/coordinator/Page.svelte (scroll handling), ui/src/coordinator/WaitRow.svelte
- **Steps:** 1. Start "Plan and add Sign in with Apple", "Fix the typo in the
  README", "Tidy up the CSS of the header"; reload. 2. Press "Send 1 answer".
  3. Open the row "Network: allow appleid.apple.com" and press Apply.
  4. Later, open a task from the list and click Coordinator again.
- **Expected:** The block she works in stays where her eyes are; the next
  thing that waits takes the place (and the focus) of the one she decided.
  Coming back to the page shows the same place as before, or the newest end.
- **Actual:** After Apply the network row disappears, a third "Ready for
  review" row appears and the whole conversation scrolls: "These wait for
  you" moves from y=270 to y=456 (`adhd-4-after-apply-jump.png` vs
  out-4 `03-net-open.png`); focus falls to `<body>`. Coming back from a task
  the page opens scrolled near the top with the last "Started a task" line
  hidden under the box (out-9 `02-back-on-coordinator.png`).
- **Why it matters for Marta:** "The screen changes under her" is the first
  thing that loses her. After each press she has to search again for where
  she was and what is left.
- **Suggested fix:** Anchor the scroll on the decided row (`overflow-anchor`
  or restore `scrollTop` relative to it), move focus to the next wait row or
  the box, and remember the page's scroll per project when leaving it. The
  missing receipt and focus are still open: ADHD-7 (2026-12-04), which the
  Coordinator thread is fixing with "You answered ... Change".
- **WCAG:** 2.4.3 Focus Order (focus lost to body)
- **Size:** small fix

### ADHD-5 minor: "Keep all 3" changes under the pointer to "Keep all 2", then a greyed "Keep lint"; the result shows for half a second

- **Area:** ui/src/review (DecisionBar.svelte result line, split keep)
- **Steps:** 1. Open "Fix the typo in the README" (three parts). 2. Press
  Show changes until "Keep all 3" appears. 3. Press it and watch the button.
- **Expected:** The button turns into one result line that stays until she
  moves on: "Kept all 3 parts into main. Undo".
- **Actual:** Sampled under the pointer every 100 ms: `+2ms Keep all 3`,
  `+119ms Keep all 2`, `+383ms Keep lint` (greyed), `+604ms Kept all 3
  parts.`, and at `+1218ms` the line is gone. Meanwhile the conversation says
  "You kept docs and tests" and only later "docs, tests and lint" (out-5
  `03-after-keep.png`). Undo is item 1 of 11 in the header's "..." menu
  ("Undo Keep"); no Undo button is on screen (still open: ADHD-7,
  2026-12-04).
- **Why it matters for Marta:** A label that counts down reads as "lint was
  not kept, press again". The real result is gone before she looks back from
  the side panel.
- **Suggested fix:** Keep the pressed label (or "Keeping...") until all parts
  are done, then show one result line with Undo that stays until she leaves
  the task.
- **WCAG:** 3.2.2 On Input (a pressed control changes meaning), loosely
- **Size:** small fix

### ADHD-6 polish: The settings card says the same thing two or three times, in red

- **Area:** ui/src/coordinator/WaitRow.svelte, ui/src/agents (NeedsCards settings card)
- **Steps:** 1. Start the Plan task. 2. On the Coordinator page open the row
  "Network: allow appleid.apple.com"; or open the task.
- **Expected:** One line for what she grants, in the normal text colour, and
  one Apply.
- **Actual:** The open row reads "Network: allow appleid.apple.com ... Apply",
  then again in red "Network: allow appleid.apple.com", then in red "Agents'
  commands can then send and fetch data there.", then a second Apply button
  (out-4 `03-net-open.png`). The task page's card adds the part name and
  "Answer" (out-1 `05-task-page.png`).
- **Why it matters for Marta:** She scans; repeated text doubles the reading
  and red marks a routine request as an alarm, competing with things that
  really need her.
- **Suggested fix:** In the open row drop the repeated title and the header's
  "Apply" (keep the button). Show the risk sentence in normal or muted text;
  keep red for a real loosening such as Bypass.
- **Size:** small fix

## Still open from earlier rounds

- still open: ADHD-10 (2026-12-04): after a reload there is no "While you
  were away" line; it shows only after a hidden tab (verified: out-6 shows
  "While you were away (40 minutes)", out-3 and out-4 after reload show none).
- still open: ADHD-6 (2026-12-04): "Ready for review" is a blue filled
  check, read as "done", on rows and on "Started a task" lines.
- still open: ADHD-8 (2026-12-04), partly fixed: "Show changes · 3" now steps
  through the parts, but its label never changes and each part looks the same
  in the side, so each press looks like nothing happened (out-5
  `01-hunt-0.png`). Five presses from the row to Keep for a three-part task.
- still open: ADHD-7 (2026-12-04): focus goes to `<body>` after "Send 1
  answer" and Apply; decided cards leave no trace. Being changed by the
  Coordinator thread, not counted again.

Fixed since 2026-12-04: ADHD-3 (task draft survives a reload: `task draft
after reload: "remember to use the black button because the designer"`),
ADHD-4 (the row says "3/4" while step 4 is open; no spinner at rest:
`document.getAnimations()` is empty 2 s after agents stop), ADHD-2 partly
(one settings card for the shared host instead of two).

Not counted, in progress elsewhere: the waits block sits in the middle of the
conversation, so at 1024x700 with four tasks its heading and first row are
scrolled out of view (out-8 `01-back-small.png`); the "waits strip above the
box" work covers this.

## What worked well

- Coming back after a reload: focus is in the Coordinator box, the waits are
  on screen 188 ms after load, the recommended answer is pre-picked, and two
  Shift+Tab presses reach "Send 1 answer".
- Calm screen: no toasts while the tasks are in the list, every animation
  stops within about 2 s of the agents stopping, the Needs you glow plays
  only when the count rises, and reduced motion turns movement off.
- Rows and the box held still while three tasks started and she typed for
  8 s (box y=747 in every sample, focus never left it); layout shifts were
  all under 0.04.
- Drafts: Coordinator box ("Draft kept" on the row), task box, quick box
  (Alt+N, Escape returns focus to the field she was in) and the task page's
  "Other" answer all survive switching and reload.
- A kept or discarded task stays in its place in the list until she moves on.
