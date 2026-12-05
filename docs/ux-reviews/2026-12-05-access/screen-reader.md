# Oleh (blind screen reader user): access round

Build: `e988bd8` (the prepared `ui/dist` and `target/debug` build), headless,
Playwright Chromium, 1440x900, scripted fake agent.
Scope: telling the Coordinator a task, following it, answering what it asks
(the questions block on the Coordinator page, question and settings cards on
the task page), reviewing and keeping a split task, coming back after a
reload. Fixtures: `small` (seeded).

Method: keyboard only (focus plus Enter, Tab, arrows, Alt+J, Escape). A
MutationObserver installed before the page loaded logged every text change in
live regions (`aria-live`, `role=status|alert|log`, the announcer) with a
time stamp; the transcript is `aria-live="off"` and was ignored. After each
action the scripts logged `document.activeElement` (role, name, state,
description, landmark), the headings and `ariaSnapshot()` of the screen.
8 runs; scripts and logs in `/tmp/ux-screen-reader/` (scratch). Screenshots:
`/mnt/project-files/ovra/ux-access-2026-12-05/screen-reader/`.

Not re-checked: approval requests (old SR-2 "Always allow" focus, SR-3
request reading). On this machine there is no sandbox, new tasks run with
Bypass, and neither the Coordinator task nor an "In my folder" task asked
for an approval. Undo after "Keep all" (old SR-8) was not reachable from the
keyboard path I took.

## Summary

Oleh can start a task, hear the Coordinator's answer, answer the questions
and the settings card on the task page, and keep a split task, so the job
can be done without sighted help, but only because he already knows where
things are. The costliest problems are around what waits for him: Alt+J
("Next thing that needs you") never reaches a question or settings card and
then says "Nothing else needs you" while two still wait; four actions drop
the focus to the page body; and "Send 1 answer" on the Coordinator page
sends an answer he never heard as his. Announcements are both too many and
missing: the wrong "2 changes to review" is said twice, while the open task
turning "Ready for review" is silent.

## Findings

### SR-1 major: Alt+J never reaches a question or settings card, then says "Nothing else needs you" while they wait

- **Area:** ui/src/task (`Footer.svelte`, the "Asks you" cards), ui/src/coordinator (`Questions.svelte`), ui/src/needs (`walk.svelte.ts`)
- **WCAG:** 2.4.3 Focus Order
- **Steps:** 1. Open the project, type "Plan and add Sign in with Apple",
  Ctrl+Enter. 2. Wait until "Needs you · 1" shows (a settings card "Network:
  allow appleid.apple.com" and the question "Should Apple sign-in show in
  the phone app too…" wait). 3. Press Alt+J three times.
- **Expected:** The first press puts the focus on the first card (its
  question text or Apply), the second on the next card. He hears what is
  asked.
- **Actual:** All three presses put the focus on the task's row in the
  Tasks navigation: `button "Plan and add Sign in with Apple Asks you 3/4"
  aria-current=page`. The third press announces "Nothing else needs you."
  while both cards are still on screen. From the row, the first card's
  Apply is 18 Tab stops away (Open a folder, Earlier tasks, the resize
  handle, breadcrumb, More, Changes, Bypass, the transcript, 7 folded
  summaries and 3 Reply buttons, Jump to latest). The cards have no heading,
  so H does not reach them either (headings: Ovra, Needs you, the task
  name, File tree, Git). The cards carry no `data-need`, so the walk falls
  back to `data-need-lead` on the row. On the Coordinator page Alt+J does
  not go to the questions block either; it leaves the page for the task.
  Screenshot: `sr1-altj-focus-on-row-cards-wait.png` (focus ring on the row,
  both cards below).
- **Why it matters for Oleh:** Alt+J is his one fast way to what waits. It
  sounds the same each time and then tells him he is done, so he stops and
  the task waits for him for nothing.
- **Suggested fix:** Put `data-need={need.key}` on each `.ask-card`
  (`task/Footer.svelte` around line 212, make it `tabindex="-1"` with
  `aria-labelledby` on its question line) and on each `button[data-row]` of
  `coordinator/Questions.svelte` (line ~145) so `showNeed` focuses the card
  itself. Add a visually hidden `h3` "Asks you" above the cards. Also
  partly still open: SR-7 (Enter on a row leaves the focus in the list).
- **Size:** small fix

### SR-2 major: Four actions drop the focus to the page body, three of them without a word

- **Area:** ui/src/coordinator (`Questions.svelte`), ui/src/review (`DecisionBar.svelte`), ui/src/task (`Footer.svelte`)
- **WCAG:** 2.4.3 Focus Order, 4.1.3 Status Messages
- **Steps and what happened:**
  1. Coordinator page, questions block: Enter on "Network: allow
     appleid.apple.com", Shift+Tab to Apply, Enter. Focus: `BODY`. Spoken:
     only the unrelated "Plan and add Sign in with Apple: 2 changes to
     review". Nothing says "Applied".
  2. Same block: pick "Website only", Ctrl+Enter (or Enter on "Send 1
     answer"). Focus: `BODY`. Nothing says the answer went out.
  3. Task page of the split task, Ready for review: Enter on "Show changes ·
     2", then back to the bar and Enter on "Show changes · 2" again (the
     first press showed only part apple-button). The second press shows
     apple-server and the button turns into "Keep all 2" under his finger.
     Focus: `BODY`, nothing spoken.
  4. Task page, question card: Enter on "Other", then Escape in the "Answer
     2" field. Focus: `BODY`.
- **Expected:** After each action the focus stays on a meaningful place
  and one short sentence says the result: the next row or the block's
  result line ("Applied: network to appleid.apple.com"; "Sent your answer:
  Website only"), "Keep all 2" itself after the button changes, the
  "Other" button after Escape.
- **Actual:** As above. On the task page the same Apply and option presses
  do it right: the focus goes to "Message to Claude" and the result line
  says "Answered apple-button: Applied: Network: allow appleid.apple.com."
- **Why it matters for Oleh:** With the focus on the body his next Tab
  starts from the top of the page (the project button in the header), and
  he does not know whether the Apply or Send happened at all.
- **Suggested fix:** In `Questions.svelte`, after `send()` and after a
  settings row's `onanswer`, focus the next row, or a `ResultLine`
  (`kit/ResultLine.svelte`, already focusable) that says what was sent when
  the block goes away. In `DecisionBar.svelte`, when the button that had
  the focus is replaced (Show changes to Keep all), focus the new primary
  button. In `task/Footer.svelte`'s Escape handler, focus the "Other"
  button again after `wording = null`.
- **Size:** small fix

### SR-3 major: "Send 1 answer" sends a preselected answer that is read as part of the question

- **Area:** ui/src/coordinator (`Questions.svelte`), ui/src/task (`Footer.svelte`)
- **WCAG:** 1.3.1 Info and Relationships, 3.3.2 Labels or Instructions
- **Steps:** 1. Start "Plan and add Sign in with Apple". 2. On the
  Coordinator page, Tab through "Questions for you" without opening a row.
- **Expected:** The row says that an answer is already chosen and which,
  for example "Should Apple sign-in show in the phone app too, or only on
  the website? Suggested answer: Website and phone app, collapsed". "Send"
  says what it sends or links to it.
- **Actual:** The row's name runs the question and the suggested answer
  together: `button "Should Apple sign-in show in the phone app too, or only
  on the website? Website and phone app"`. Then "Send 1 answer". Pressing
  it sends "Website and phone app" for him, though he never picked or heard
  it as an answer. On the task page the same suggestion is marked by the
  `primary` colour only (`class:primary={body?.recommended === o}`), with
  the reason in a `title`; the button names are "Website and phone app",
  "Website only", "Other", nothing says "suggested". Screenshot:
  `sr3-send-1-answer-preselected.png`.
- **Why it matters for Oleh:** He answers a question on behalf of his
  project without knowing what he said. A sighted user sees the grey answer
  at the row's end and the filled button.
- **Suggested fix:** In `Questions.svelte`, give the row an `aria-label`
  like `${question}. Answer to send: ${answer} (suggested)` (or "No answer
  yet") and let "Send N answers" have `aria-describedby` pointing at a
  visually hidden list of what will be sent. In `task/Footer.svelte`, add a
  visually hidden ", suggested" to the recommended option and put the
  reason in `aria-describedby` instead of `title`.
- **Size:** small fix

### SR-4 major: Opening a settings row puts the focus in an empty answer field, past what Apply changes

- **Area:** ui/src/coordinator (`Questions.svelte`, `focusWhenAlone`), ui/src/requests (`SettingsRequest.svelte`)
- **WCAG:** 2.4.3 Focus Order, 1.3.2 Meaningful Sequence
- **Steps:** 1. Coordinator page, questions block. 2. Enter on "Network:
  allow appleid.apple.com Apply". 3. Tab.
- **Expected:** The focus lands on the change and its risk ("Network:
  allow appleid.apple.com. Agents' commands can then send and fetch data
  there.") or on Apply with that text as its description; Tab then reaches
  Apply and Not now.
- **Actual:** The focus goes to an empty `textarea "Answer in your words"`
  (the row has no options, so `focusWhenAlone` fires). He hears "Answer in
  your words, edit". The change list, the risk line, Apply and Not now are
  above the field, so Tab goes on to the next question and then "Send 1
  answer"; he reaches Apply only by Shift+Tab. Apply has no
  `aria-describedby`, so when he finds it he hears only "Apply". The row's
  name ends with "Apply", which sounds like an instruction rather than the
  state. Screenshot: `sr4-settings-row-focus-in-field.png`.
- **Why it matters for Oleh:** This is a security loosening (network to a
  new host). He should hear what it opens before anything else, and the
  buttons that decide it should follow in reading order.
- **Suggested fix:** Do not autofocus the field for a settings row; focus
  the change list (`tabindex="-1"`) or Apply. Give Apply
  `aria-describedby` with the change and risk lines (`SettingsRequest.svelte`
  line ~87). Name the row "Network: allow appleid.apple.com, waits for
  Apply". Security-adjacent UI: reviewer agent per the rules.
- **Size:** small fix

### SR-5 major: The wrong things are announced and the open task turning "Ready for review" is silent

- **Area:** ui/src/notify, ui/src/shell (announcer), ui/src/agents (`Transcript.svelte` spoken line)
- **WCAG:** 4.1.3 Status Messages
- **Steps and what was spoken (polite):**
  1. Start "Plan and add Sign in with Apple". About 0.5 s after the task
     starts: "Plan and add Sign in with Apple: 2 changes to review". The task
     is "Asks you", step 3 of 4, and Keep is not offered.
  2. On the task page, three "Claude: …" lines replace each other in the
     spoken region within 260 ms: "Plan: one part adds…", "One question
     waits for you; the parts go on.", "Decided: I test on the website
     first…". Only the last one is likely heard; the one that says a
     question waits is cut off. Then "Needs you: 1."
  3. Apply on the Coordinator page: "Plan and add Sign in with Apple: 2
     changes to review" again, instead of the result of Apply.
  4. Stay on the task page after answering both cards. About 8 s later the
     status changes from "Asks you" to "Ready for review" and "Ask for
     changes" / "Show changes · 2" appear: nothing at all is spoken (eight
     one-second samples, 0 messages).
- **Expected:** One sentence per event that matters to him: "A question
  waits" when a question arrives, "Plan and add Sign in with Apple is ready
  for review" when the task (not a part inside it) is ready, also when the
  task is open; no review toast while Keep is not possible.
- **Actual:** As above. Still open: old SR-4 (one action, several
  announcements; the placeholder "Started a task: the task , Working" is
  still spoken before the real name).
- **Why it matters for Oleh:** He hears "changes to review" too early, goes
  there and finds no Keep; later, when it is true, he hears nothing and
  waits. "Too many announcements are as bad as none", and here the one he
  needs is the missing one.
- **Suggested fix (flow change):** (a) Speak a task's "N changes to review"
  only when the task itself is Ready for review, and once; for the open
  task speak its status change through the task header's own status
  (`role="status"` on the "Asks you / Ready for review" word, or
  `announce()` on change). (b) Queue the transcript's spoken line: within
  ~1 s, join new lines instead of replacing them, and put a question that
  waits first. Either way, a repeated toast must not stand in for an
  action's result.
- **Size:** flow change

### SR-6 minor: A split task's Keep waits until every part was on screen, and nothing says so

- **Area:** ui/src/review (`DecisionBar.svelte`), ui/src/side
- **WCAG:** 3.3.2 Labels or Instructions
- **Steps:** 1. The Sign in with Apple task is Ready for review. 2. Alt+J
  (focus on "Show changes · 2", good). 3. Enter: the side opens on part
  apple-button, the focus goes to the tab "Changes 2". 4. Back to the bar.
- **Expected:** After step 3 he hears "Part 1 of 2: apple-button. Keep waits
  until you look at apple-server too", or the bar says it.
- **Actual:** Nothing is spoken. The bar still says "More, Ask for changes,
  Show changes · 2". The only hint is the unpressed `button "apple-server
  1"` in the side's "Changes of" group. The diff itself reads well ("added
  line 1: Sign in with Apple."). Screenshot: `sr6-show-changes-no-keep.png`.
- **Why it matters for Oleh:** He thinks Show changes did nothing or that
  Keep is broken, and has to explore the side to find the second part.
- **Suggested fix:** When Show changes opens a part of a split task,
  `announce()` which part and how many remain; give "Show changes" an
  `aria-describedby` with the `waits` sentence the bar already computes for
  Mod+Shift+K (line ~337).
- **Size:** small fix

### SR-7 minor: The question radios on the Coordinator page ignore the arrows and read their consequence as the name

- **Area:** ui/src/coordinator (`Questions.svelte`)
- **WCAG:** 2.1.1 Keyboard, 4.1.2 Name, Role, Value
- **Steps:** 1. Open the question row. 2. Tab to the first radio,
  ArrowDown.
- **Expected:** Arrows move and select within the radiogroup ("2 of 2");
  one Tab stop for the group; the consequence is a description.
- **Actual:** ArrowDown does nothing (the block's own arrow handler only
  knows rows); each radio is its own Tab stop; the name is "Website and
  phone app One more screen to change". Digits 1 to 4 pick an option, but
  nothing tells him. Still open in spirit: old SR-6 ("How it runs" menu
  items still ignore ArrowDown, checked again in this round). On the task
  page the "Other" field is labelled "Answer 2", a number instead of the
  question.
- **Why it matters for Oleh:** The radio role tells his screen reader to
  use arrows; when they do nothing he assumes there is one option.
- **Suggested fix:** Roving tabindex with ArrowUp/Down/Left/Right in
  `.opts`; put the consequence in a span referenced by `aria-describedby`.
  Label the task page field "Your answer to: <question>"
  (`task/Footer.svelte` line ~281).
- **Size:** small fix

### SR-8 minor: Task rows read "Asks you 3/4"; the same words mean two things

- **Area:** ui/src/list (`Row.svelte`), ui/src/needs (popover)
- **WCAG:** 1.3.1 Info and Relationships
- **Steps:** Tab to the task's row in "Tasks", and to the "Decides" radios
  in the Coordinator header.
- **Expected:** "Plan and add Sign in with Apple, waits for your answer, 3
  of 4 steps done".
- **Actual:** The row's name is "Plan and add Sign in with Apple Asks you
  3/4". "3/4" is read "3 slash 4" (NVDA) or "three quarters" (VoiceOver);
  the "3 of 4 steps done" text is only a `title` on an inner span, which is
  not part of the name (`Row.svelte` line 83). "Asks you" is also the name
  of a "Decides" radio in the page header, so by ear a task status and a
  setting sound the same. The Needs you popover says "3 results to review"
  while the announcer says "3 changes to review" for the same task.
- **Why it matters for Oleh:** He hears the row, not the colours and icons,
  so the words are all the status he gets.
- **Suggested fix:** Render the count as `<span aria-hidden="true">3/4</span>`
  plus a visually hidden "3 of 4 steps done"; use one word for "changes to
  review" everywhere.
- **Size:** small fix

### SR-9 polish: The Coordinator's log flickers as parts change status

- **Area:** ui/src/coordinator (`Page.svelte`, the waits list in the log)
- **Steps:** Start "Fix the typo in the readme" (default way, three parts).
- **Actual:** Within 150 ms the item "These wait for you: Fix the typo in
  the readme, Ready for review" is added to and removed from the
  `role="log"` three times while the task flips between "Working" and
  "Ready for review"; each insertion is new log content that a screen
  reader may speak again. (The fake is fast, but parts asking for review
  while their lead still works is the normal case.) The waits strip is
  being reworked by another thread, so only the flicker is reported.
- **Suggested fix:** Debounce the waits item (~500 ms of a stable status),
  or keep it outside the log and mark it `aria-live="off"`.
- **Size:** small fix

### SR-10 polish: Still open from earlier rounds, in one line each

- Still open: old SR-5 (the Tasks navigation is a flat run of buttons, no list).
- Still open: old SR-6 ("How it runs" menu items ignore ArrowDown).
- Still open: old SR-7 (Enter on a task row leaves the focus in the list; no heading for what waits).
- Still open: old SR-11 (two "More" buttons in a task ready for review;
  "main.rs src , modified"; new: the side tab "Parts , a part waits for
  you" and step items "Read how sign-in works now , done" with a space
  before the comma; transcript folds "New on your task's board · New on
  your task's board · New on your task's board" repeat with no content).
- Seen once, not isolated: the message field of a three-part task in review
  was named "Message to Claude Message to Claude".

## What worked well

- Opening the project puts the focus in "Tell the Coordinator what to do";
  after a reload he lands there again and hears "Needs you: 1."
- The Coordinator's conversation is a labelled `role="log"`; the answer to
  a question is spoken without moving the focus.
- On the task page, Apply and an option button put the focus in "Message
  to Claude" and a single result line speaks ("Answered apple-button:
  Applied: Network: allow appleid.apple.com.", "Answered: Website only").
- Alt+J on a task ready for review focuses "Show changes · 2" (old SR-1 is
  fixed for the whole-task case), and "Keep all 2" says "Kept all 2 parts."
- The steps are a labelled list with "done" and "now" in words, not only
  icons. The diff reads "added line 1: Sign in with Apple." with the line
  buttons out of the Tab order.
- The "Decides" control is a real radiogroup: arrows move and select.
- The "Needs you · 1" popover is a labelled dialog, and Escape returns the
  focus to its button.
