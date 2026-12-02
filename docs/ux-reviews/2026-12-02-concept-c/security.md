# Sofia, the careful approver: concept C "new window"

Build: d94586a plus the local ListShell CSS fix (shared `ui/dist`), headless,
scripted fake agent, Chromium 158.0.8127.36, 1280x800 (also 1440x900 and
1100x700, light and dark).
Scope: access chips (top bar and Coordinator header), the task header chip
and its menu, "Change access..." in a request, the Full access and Work alone
risk boxes, Settings > Access, permission requests in the task dock (Allow
once, Always allow, the saved-answers opt-in), "What it did without asking"
(side > Activity), "Work in my folder" against a copy, and the review dock's
Keep. Fixtures: `small` (seeded). Tasks named "Harsh ..." (400-character
`curl` command), "Sandboxed ..." (`npm test` twice) and the default script
(an edit to `README.md`) were used to get real requests.

## Summary

Sofia can read most requests in full, the words for every level are honest
about having no sandbox, and stray keys never answered a request in the dock.
But the access menus break her main rule, "allow needs a deliberate act".
Picking a looser level in "Change access..." puts the risk box and its focused
confirm button below the bottom of the window, so one unseen Enter turns on
Work alone plus project-wide unsandboxed commands and runs the waiting
network command. In the project menu, two Enter presses in a row give every
new task Full access. After "Always allow" the dock says "Allowed once".
"Work in my folder" stays on for the next task, and nothing in the task
header says the task edits her real files. The pieces are careful one by one,
but the paths between them are where she would let something through by
accident.

(Confirmed from the brief, not repeated below as they are not access issues:
the top bar says "Needs you · 3" while the list says "Needs you · 1" for one
split task; the row says "waiting 1 min" while the header says "waiting under
1 min" two seconds after the start; "New tasks: Edit files" shows in both the
top bar and the Coordinator header, see SEC-12.)

## Findings

### SEC-1 blocker: the risk box of "Change access..." opens off-screen with its confirm button focused; one unseen Enter loosens the whole project and runs the waiting command

- **Area:** ui/src/access (`AccessChip.svelte` `.place`, `AccessMenu.svelte` `focusBox`)
- **Steps:** 1. 1440x900 (also 1280x800). Start "Harsh check of the build
  artifacts" with Options > "One agent, no Coordinator"; open the task.
  2. In the request box ("Wants to run a command", the `curl` command),
  press "Change access...". 3. Click "Work alone". 4. Press Enter.
- **Expected:** the menu fits in the window (it opens upward from the dock).
  The risk box is in view before any button in it has focus. A confirm that
  loosens a project-wide switch and runs a command needs a press she can see.
- **Actual:** the menu opens downward from the dock and is cut off at the
  window edge (menu top y=646, height 417, in a 900 px window). After the
  click on Work alone nothing visible changes. The risk box ("On this computer
  nothing contains a command once it runs ... Commands then run without asking
  for every task at Work alone in demo-app on this computer, running ones
  too") is drawn at y=1193, below the window, and its button "Use Work alone
  and run the 1 waiting command" gets the focus (`inView=false`). The Enter
  sent `agents.set_access {level:"work_alone", run_waiting:["perm1"]}` and
  `policy.set {... "unsandboxed_commands":true}`. The network command ran and
  the task went to "Ready for review · Work alone". Full access is below the
  fold too. (`sec-change-access-risk-offscreen-1440-light.png`)
- **Why it matters for Sofia:** this is the exact accident she guards
  against. She loosened a whole project and ran a network command she was
  still reading, without ever seeing the risk sentence.
- **Suggested fix:** place the popover with collision handling (open upward
  when the space below is short, cap its height at the window and scroll
  inside). Scroll the risk box into view when it appears. Do not move focus to
  the confirm button: focus the box or Cancel, and arm the confirm after
  `ARM_MS` as `ApprovalBox` does. Add an e2e check that `access-confirm` is
  inside the window at 1280x800 when opened from a request.

### SEC-2 major: two Enter presses in the access menu give Full access to every new task

- **Area:** ui/src/access (`AccessMenu.svelte`)
- **Steps:** 1. Top bar "New tasks: Edit files". 2. Move focus to "Full
  access" (Tab or arrows). 3. Press Enter twice quickly (a double tap, or a
  key that repeats).
- **Expected:** the second press is not taken as a yes. The confirm button is
  disabled for a moment after the risk box appears (as the approval box does
  with `ARM_MS` = 500 ms and its "second press is not the first one repeated"
  guard), and repeated keys are ignored.
- **Actual:** the first Enter opens the risk box and moves focus to "Give
  full access for every new task in demo-app". The second Enter, a few ms
  later, confirms it. `policy.set {"full_access":true,"new_tasks":"full_access"}`
  went out. The chip now says "New tasks: Full access" and nothing offers
  Undo, only a screen-reader announcement. The next task ran its network
  command without asking. (A double click with the mouse did not confirm:
  the second click lands on the now inert radio.)
- **Why it matters for Sofia:** the "second press under the risk sentence"
  (ADR 0019) is the only thing between her and Full access. A held or doubled
  key gets past it.
- **Suggested fix:** in `AccessMenu`, arm `access-confirm` after `ARM_MS`, as
  `ApprovalBox` arms its opt-in, and ignore `event.repeat`. Better still, put
  the focus on the box or Cancel, not on the confirm. (small)

### SEC-3 major: after "Always allow" the dock says "Allowed once", and the "Undo the rule" button disappears at once

- **Area:** ui/src/task (`Footer.svelte`: `footer.answer(resultText(decision, asked))`), seen in ui/src/centre
- **Steps:** 1. Start "Sandboxed run of the tests" with "One agent, no
  Coordinator"; open it. 2. In the request for `npm test`, press "Always allow
  exactly this command in this project".
- **Expected:** the line left in the dock says what was saved ("Allowed and
  saved: exactly this command now runs in demo-app without asking"), with
  "Undo the rule" or a link to Settings > Access.
- **Actual:** `permissions.answer {always:true}` was sent. The agent ran the
  second `npm test` without asking and finished, so the box went away with
  its "Undo the rule". The dock now says "Allowed once. A command that ran
  cannot be undone." The same happens after the saved-answers opt-in on a
  folder task. There, a project-wide switch (saved answers) was also turned on,
  and the dock says nothing about it.
  (`sec-always-allow-says-allowed-once-1280-light.png`)
- **Why it matters for Sofia:** she is told the opposite of what happened.
  She believes she allowed one command, but a standing rule now exists,
  maybe with saved answers turned on for the whole project.
- **Suggested fix:** `ApprovalBox` should give its own result text through
  `onanswer` (the `savedText` line, including "Saved answers are on: turn them
  off in Settings > Access"). `Footer` then keeps that line, with "Undo the
  rule", instead of building `resultText` again. (small)

### SEC-4 major: a notification about the open request covers that request (the command, Deny and Always allow) and stays

- **Area:** ui/src/notify (`Notifications.svelte`, placement and `cardInSight`), mounted by ui/src/shell
- **Steps:** 1. Start a task that asks (for example "Harsh ..." or
  "Sandboxed ..."). 2. While on the Coordinator page, the toast "<task> needs
  you: Run curl ..." appears. 3. Open the task from the list.
- **Expected:** once the request's own box is on screen, the toast for it
  goes away. A toast never lies over a request's text or buttons.
- **Actual:** at 1280x800 the toast stays on the task page and lies over the
  middle of the approval box: over the last lines of the `curl` command and
  the agent's reason, and in the `npm test` case over the "Always allow"
  label and the "Runs whatever this project's scripts say" line. Playwright
  could not click "Always allow" for 30 s because "notifications ... intercepts
  pointer events". The toast was still there after 10 s.
  (`sec-toast-covers-command-1280-light.png`)
- **Why it matters for Sofia:** she reads every request in full before she
  answers. Here the part of the command she has to check is hidden by a toast
  that repeats a shortened copy of it.
- **Suggested fix:** dismiss approval toasts whose request box comes into
  sight (`cardInSight` already decides this for new toasts; also apply it to
  toasts that are already shown when the page changes). In the list window,
  keep the stack away from the centre's dock.

### SEC-5 major: "Work in my folder, not in a copy" stays on for the next task, under a page that says every task works in a copy

- **Area:** ui/src/coordinator (`Box.svelte`, composer `how`)
- **Steps:** 1. Coordinator box > Options > "Work in my folder, not in a
  copy". Start "Fix the typo in the readme". 2. Type the next task, "Write
  release notes for the README", and press Enter.
- **Expected:** the risky mode is for one task. The next task goes back to a
  copy, or the box clearly warns that it will work in the real folder.
- **Actual:** the summary under the box still says "All of demo-app · Work
  in my folder · Claude". The second task is only held back by "... works in
  your folder. One task at a time works there." Once the first task ends, the
  next Enter would start another task on her real files. The page above still
  says, in bold, "Each task works in a **separate copy** of your project". The
  same stickiness holds for "One agent".
  (`sec-folder-mode-sticky-1280-light.png`)
- **Why it matters for Sofia:** copies are her safety net (Discard, review
  before Keep). A quiet setting that removes the net for every later task is a
  loosening she never chose for those tasks.
- **Suggested fix:** reset `how` to the default after a folder (and research)
  task starts, or show the folder choice as a warm chip next to Start ("In
  your folder") that she must see. Change the intro sentence while the folder
  mode is on. (small for the reset)

### SEC-6 major: a task in her own folder looks like a copy task: no mark in the header or row, and the side says "Task's copy: No changes to review"

- **Area:** ui/src/centre (`TaskCentre.svelte` header), ui/src/side (`Side.svelte` scope), ui/src/list (row)
- **Steps:** 1. Start a task with "Work in my folder, not in a copy" and open
  it. 2. Look at the header and the list row. 3. Open the side > Changes.
- **Expected:** at a glance, the header (and the row) says "In your folder"
  or similar, beside the access chip. The side has no "Task's copy" for a task
  without one, and Changes shows the edits in the real folder.
- **Actual:** the header shows "Wants approval · waiting under 1 min", "Ask
  first · No sandbox", Stop. It looks like any copy task except for the
  missing "From your message". The only place that says "your folder" is
  inside the access menu ("This task works in your project folder, not in a
  copy ..."). The side opens on "Task's copy", which says "No changes to
  review", while the agent edits `README.md` in the real checkout. "Your
  project" shows the git panel with changed files and "Commit 2 files".
- **Why it matters for Sofia:** "is it clear whose changes are whose" is one
  of her checks. Here the screen suggests nothing has changed while her real
  files are being edited.
- **Suggested fix:** add a header fact for direct sessions ("In your folder",
  warm) next to the access chip and the same word on the row. For
  `mode === "direct"`, hide the "Task's copy / Your project" switch and open
  Changes on the project's working-tree changes.

### SEC-7 major: the request never says where it runs (copy or real folder), and the folder task's Full access risk talks about a copy and Discard it does not have

- **Area:** ui/src/task (`Footer.svelte` passes no `where` to `ApprovalBox`), ui/src/access (`words.ts` `riskSentence`)
- **Steps:** 1. Folder task: the request "Wants to change a file README.md".
  2. Copy task: the request "Wants to run a command". 3. On the folder task,
  header chip > Full access.
- **Expected:** each request says "in its copy of demo-app" or "in your
  folder demo-app" (the box supports `where`; the board passed it). The Full
  access risk for a folder task says that every change lands in her real
  files and there is nothing to Discard.
- **Actual:** both requests look the same: no place line, although
  `request.cwd` is `.../worktrees/<id>/t1/agent` for one and the project root
  for the other. The folder task's risk box says "Discard cannot undo what it
  changes outside its copy". There is no copy and no Discard.
- **Why it matters for Sofia:** "inside or outside the project, which path"
  is the first thing she reads. The same "Allow once" means "edit a scratch
  copy" in one task and "edit my real file now" in the other.
- **Suggested fix:** pass `where` from the task ("its copy of demo-app" or
  "your folder") to `ApprovalBox` in `Footer`. Give `riskSentence` a
  direct-mode variant ("It changes your project folder itself; there is no
  copy to discard."). (small)

### SEC-8 major: the end of a long command is hidden in a 4-line box with no sign that more follows

- **Area:** ui/src/approvals (`ApprovalBox.svelte` `.code`)
- **Steps:** 1. "Harsh ..." task, open it. 2. Read the `curl` request.
- **Expected:** the whole command is visible before Allow, or the box shows
  clearly that it is cut ("12 more characters, show all"), and scrolling it is
  obvious.
- **Actual:** the `pre` is 104 px high and its content 148 px
  (`scrollH=148 clientH=104`). The fifth line is half cut at the bottom edge
  and there is no scrollbar, fade or "more" hint. The tail of the command,
  where a `; rm -rf` or a second host would be, is only visible if she thinks
  to scroll inside the box. At 1100x700 it looks the same. In "What it did
  without asking" the same command is one line with an ellipsis, and the full
  text is only in a hover `title`.
- **Why it matters for Sofia:** "command shown in full" is her first check.
  A command whose end she did not see is a command she did not approve.
- **Suggested fix:** when the command is longer than the box, show "Show the
  whole command (N lines)" that expands it in place, and keep Allow disabled
  until the box was expanded or scrolled to the end. In `DidAlone`, wrap the
  command or let it be expanded with the keyboard.

### SEC-9 minor: the saved-answers opt-in cuts its own risk sentence, and its buttons overflow the box

- **Area:** ui/src/approvals (`ApprovalBox.svelte` slot line uses `Cut`; `.acts` row)
- **Steps:** 1. Folder task, request to edit `README.md`. 2. Press "Always
  allow README.md in this project".
- **Expected:** the full risk is readable before the second press:
  "Nothing contains it on this computer. Saved answers also let this
  project's other auto and folder rules count here, for every task, without
  asking."
- **Actual:** the line is cut to "... Saved answers also let this project's
  other auto and ...". The part that says it reaches every task is lost. The
  row "Turn on saved answers on this computer and allow / Cancel / Deny /
  Allow once" is wider than the box: "Allow once" ends at x=1205 while the
  box ends at about x=1100 (1280x800). The label "Always allow exactly this
  command in this pro..." is cut the same way.
  (`sec-optin-risk-cut-1280-light.png`)
- **Why it matters for Sofia:** the opt-in is a project-wide loosening. Its
  risk sentence is the one line she must read whole.
- **Suggested fix:** let the slot line wrap while `confirming` (and for
  `offer.label`). While the opt-in shows, wrap the buttons row onto two lines,
  or hide Allow once and Deny. (small)

### SEC-10 minor: the conversation shows "Edited 1 file" for an edit that still waits for her answer

- **Area:** ui/src/task (`Conversation.svelte` tool group summary)
- **Steps:** 1. Folder task. 2. Before answering the request, read the
  conversation.
- **Expected:** a waiting call reads as waiting ("Wants to edit README.md"),
  and the group summary counts only what ran.
- **Actual:** the group says "Edited 1 file, ran 1 command +1 −1", with
  "Edit README.md" under it, while the dock asks "Wants to change a file". In
  the copy task, "Run curl ..." also shows before the answer.
- **Why it matters for Sofia:** past tense tells her it already happened. On
  her real folder that changes whether she thinks Deny still matters.
- **Suggested fix:** mark tool uses with an open permission request as
  "waiting for you" and leave them out of the past-tense count until they run.

### SEC-11 minor: Full access is drawn in the same quiet grey as any other level

- **Area:** ui/src/access (`NewTasksChip.svelte`, `FullAccessTasks.svelte`, `AccessChip.svelte`)
- **Steps:** 1. Give new tasks Full access and start a task. 2. Look at the
  top bar and the task header, light and dark.
- **Expected:** a loosened state stands out (warm colour, the shield-alert
  icon) everywhere it is named, as it does on the list row.
- **Actual:** "1 task with full access", "New tasks: Full access" and the
  header chip "Full access" are all `rgb(155,163,174)` on transparent (dark)
  and the same grey in light. Only "· No sandbox" beside it is warm. The top
  bar chip keeps the plain shield icon at Full access. The list row's "Full
  access" is warm, so the most visible places are the least marked.
  In the menu, the Full access row looks like the other levels; its line
  "Asks only about 3 things" does not say what it skips.
  (`sec-full-access-grey-1440-dark.png`)
- **Why it matters for Sofia:** she must notice at a glance that some task
  works as her, on the whole computer. Grey text in a busy top bar is easy to
  miss.
- **Suggested fix:** use the warm token and `shield-alert` for every Full
  access label (the top bar chip, the loosened line, the header chip), as the
  row does. Change the menu line to "Runs everything as you except 3 things".
  (small)

### SEC-12 minor: the Coordinator header repeats the top bar's project chip, and the access popover starts focus on a level that is not chosen

- **Area:** ui/src/coordinator (`Page.svelte`), ui/src/access (`AccessMenu.svelte`, `Popover`)
- **Steps:** 1. Coordinator page: the top bar and the header both show
  "New tasks: Edit files" (two `new-tasks-access` buttons, both visible).
  2. Open either one and look at the focus.
- **Expected:** one place for the project default. Inside a task, the header
  chip is the task's level, and the top bar is the project's. In the radio
  group, focus starts on the checked level.
- **Actual:** two identical controls on one page, each with its own popover.
  On a task page, "New tasks: Full access" in the top bar and "Edit files" in
  the header sit side by side without labels that tell project from task.
  Focus opens on "Ask first" (`tabindex=-1`, `aria-checked=false`), although
  `tabStop` is "Edit files".
- **Why it matters for Sofia:** two chips that say the same thing make her
  doubt which one governs a task, and focus on an unchosen radio invites an
  accidental Enter on a level she did not pick.
- **Suggested fix:** drop the chip from the Coordinator header (the spec
  moves the task chip to the task header). In the top bar, name the scope
  ("demo-app new tasks: ..."). Let the popover focus the checked radio.
  (small)

### SEC-13 minor: "What it did without asking" offers no way to take a saved answer back, and its wording is tool jargon

- **Area:** ui/src/access (`DidAlone.svelte`)
- **Steps:** 1. After "Always allow" on `npm test`, open the side >
  Activity.
- **Expected:** next to "Your saved answer: npm test", a "Remove this
  answer" button (or a link to it in Settings > Access). Plain words for the
  tool.
- **Actual:** "Allowed Bash / npm test / Your saved answer: npm test.
  2026-12-02 01:23:55" and "Allowed Write / HARSH.md / Its access level allows
  this." For the Full access `curl` it says "Your rule: full access", which is
  not a rule she wrote. There is no way to remove the answer here; Settings >
  Access > "Never asks about" has the remove button. The conversation's two
  "Ran npm test" lines do not show that the second one ran on her saved
  answer.
- **Why it matters for Sofia:** she audits what ran without her, and when
  she finds a rule she did not mean, she wants to undo it from that spot.
- **Suggested fix:** add a "Remove" (or "Open in Settings > Access") action
  on rows whose reason is a saved answer. Use "Ran a command" / "Wrote a
  file" for the head. Say "Allowed by Full access" instead of "Your rule".
  Mark auto-allowed calls in the conversation with a small "without asking"
  tag.

### SEC-14 minor: Settings says saved answers are off and "will ask again", while a saved answer just ran without asking

- **Area:** ui/src/access (`words.ts` `savedAnswersSwitch`, `AccessPane.svelte`)
- **Steps:** 1. "Sandboxed run of the tests", press "Always allow exactly
  this command". 2. The agent runs `npm test` a second time without asking
  (Activity: "Your saved answer: npm test"). 3. Open Settings > Access.
- **Expected:** the sentence matches what happens: saved answers count in
  tasks that run in a sandbox, and ask again only in tasks without one.
- **Actual:** "Saved answers on this computer: Off. The 1 saved answer below
  asks again until you turn this on." This happens because the fixture's
  session reports its own sandbox while the computer reports none. The UI
  speaks for the computer, and the task's sandbox decided it.
- **Why it matters for Sofia:** she reads Settings as the truth about what
  runs unasked. Here it says the rule is asleep while it is in use.
- **Suggested fix:** word the switch per scope: "Off: in tasks without a
  sandbox, the saved answers below ask again. Tasks in a sandbox use them."
  (small)

### SEC-15 polish: a stray key in the Coordinator box starts tasks with no pause, which matters most when new tasks have Full access

- **Area:** ui/src/coordinator (`Box.svelte`)
- **Steps:** 1. Focus in the Coordinator box. 2. Type "ok" and press
  Ctrl+Enter (or Enter) a few times in a row, as a person who wanted to send
  in another field would.
- **Expected:** a task starts only from a deliberate press. The same text
  sent twice within a second does not start two agents.
- **Actual:** 9 tasks named "ok" started in about 3 s and all ran ("Needs you
  · 9"). With "New tasks: Full access", each would run as her with network
  access.
- **Why it matters for Sofia:** agents may start only from a person's
  action. A repeated key is not an intention.
- **Suggested fix:** ignore `event.repeat`, and ignore a second start with
  the same text within about 1 s. Clear the field at once on start (it is
  cleared, but the repeated keys still land). (small)

## What worked well

- No stray key answered a request in the dock. Enter and Ctrl+Enter typed
  while a request appeared did nothing, because the box only listens while it
  has focus. Opening a task leaves focus off the buttons, and the 500 ms arm
  holds.
- The request box names the action plainly ("Wants to run a command"), shows
  the agent's reason as a claim ("The agent says: ..."), and says why Always
  allow is not offered ("not offered for commands that use the network").
  "Allow once" is the button's real name, and Deny sits next to it.
- The saved-answers opt-in is a real second press: the first press only
  shows the risk, and focus moves to a disabled-for-a-moment "Turn on saved
  answers on this computer and allow".
- Every level line and the sandbox sentence are honest without a sandbox
  ("Ovra checks what the agent names, but cannot contain what a command does
  once it runs"). The Full access risk box lists what still asks and that
  scheduled tasks stay at Work alone.
- Settings > Access lists saved answers ("Never asks about", with date and
  remove), folder rules, and the "Always asks, even with full access" list,
  all in one place.
- "What it did without asking" exists per task and says why each step did
  not ask.
- Keep is not offered before Show changes, and a double click on "Show
  changes" did not keep. The line "Keep adds these changes to your project.
  Nothing is uploaded." is exactly what she wants to read before Keep.
- The top bar names loosened tasks ("1 task with full access") with Turn off
  and "Stop these agents" one click away.

## Screenshots

In `/tmp/claude-0/ux/security/keep/`:

- `sec-change-access-risk-offscreen-1440-light.png` (SEC-1)
- `sec-toast-covers-command-1280-light.png` (SEC-4, SEC-8)
- `sec-always-allow-says-allowed-once-1280-light.png` (SEC-3)
- `sec-folder-mode-sticky-1280-light.png` (SEC-5)
- `sec-full-access-grey-1440-dark.png` (SEC-11)
- `sec-optin-risk-cut-1280-light.png` (SEC-9)
