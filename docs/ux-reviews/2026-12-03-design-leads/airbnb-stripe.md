# Ovra design critique: Airbnb and Stripe (2026-12-03)

Material: the 1440x900 walk with the fake agent. I looked at every dark screenshot (01 to 50) and the light ones for 01,
02, 05, 08, 13, 19, 27, 33, 39 and 41. I skipped items already listed in the 2026-12-02 reviews unless the screenshots
still show them in a new form. Where a finding is a variant of a known item, the finding says so.

## Airbnb - verdict

The calm, rounded surfaces and the plain sentences ("Keep adds these changes to your project. Nothing is uploaded.")
already earn trust. Moments of decision are where it fails: the screen asks for a confident "Keep all 3" while hiding
the warning, the review, or the way back. Empty states also open with warnings instead of an invitation.

### ABB-1 In a narrow window, Keep is the only action left

- Screens: 38 (vs 27)
- Problem: At 1024x720 the decision bar shows only "..." and "Keep all 3". "Show changes", "Ask for changes",
  "Discard" and the "1 of 3 parts seen." line are gone. The easiest path is to keep three parts without looking, and
  that is the one action a non-expert should never take blind. This is the task view with the side panel closed, not
  the case fixed under LAP-1.
- Fix: small. Below the breakpoint, keep "Show changes" (secondary) next to "Keep all 3" and move only "Ask for
  changes" and "Discard" into "...". Keep the "1 of 3 parts seen." line, because it is what makes Keep safe.
- Severity: high

### ABB-2 "Keep all 3" contradicts "You can keep one version"

- Screens: 27, 32, 38
- Problem: The only warning that the three parts conflict ("3 parts changed NOTES.md. You can keep one version") is in
  small grey text inside a run-on line behind a tiny triangle. The filled primary button right below says "Keep all
  3". The person gets two opposite instructions, and the louder one is the wrong one.
- Fix: flow. A) When parts overlap, the primary button becomes "Choose a version..." (opens the parts side by side),
  and one calm line sits above the bar: "docs, tests and lint all wrote NOTES.md. Keep one." B) Keep "Keep all 3"
  but disable it, with that same sentence as its reason, and keep each part's own Keep. I recommend A: it turns the
  conflict into the next step instead of a dead end. (This is part of the known "split task" flow item; the
  contradiction itself is new.)
- Severity: high

### ABB-3 The Needs you popover asks for approval with less context than the task does

- Screens: 07 vs 08, 11
- Problem: In the task, the request box says where the change happens ("in your folder shop-app" or "in its copy of
  shop-app") and what Always allow risks ("No sandbox. With Always allow, ..."). The same request in the "Needs you"
  popover shows only "Wants to run a command / ls -la / Deny / Allow once". How much a person knows when they decide
  depends on where they clicked. The popover cards also cut the task's name to "Write the notes · Write the docs n...".
- Fix: small. Each popover card gets the same one-line "where" after its title (for example "Wants to change a file ·
  in its copy"). Cards for tasks in your folder also get the risk line. Name the part as "Write the notes · docs".
  The wording is security copy, so the reviewer agent checks it.
- Severity: high

### ABB-4 After Keep, Undo is hidden in "..."

- Screens: 14, 15
- Problem: After Keep, the footer says "Kept. In your folder on main, not committed yet." with no Undo next to it.
  "Undo Keep" is only the first entry of a 12-item "..." menu. The owner's rule is "act + Undo" with no confirmation
  dialog. That rule only builds confidence if the person can see the Undo at the moment they act.
- Fix: small. Add a text button at the end of that line: "Kept. In your folder on main, not committed yet. Undo". It
  stays for as long as the undo is possible (see the known item about Undo disappearing).
- Severity: medium

### ABB-5 The risk sentence and the Always allow control do not fit the request

- Screens: 08, 11, 18
- Problem: On a file write in the task's own copy (11), the box says "No sandbox. With Always allow, this runs as you
  without asking." The word "runs" fits commands, not edits. "Always allow NOTES.md in this project" is styled like a
  caption under the risk line, so it reads as an explanation rather than a button.
- Fix: small. Give file changes their own sentence: "With Always allow, later changes to NOTES.md skip this
  question." Give the Always allow control a visible affordance (a quiet text button with an underline or icon on
  hover) while keeping it lower in weight than Deny and Allow once. Security copy, so the reviewer agent checks it.
- Severity: medium

### ABB-6 The first screen opens with two warnings and "No tasks yet."

- Screens: 02, 04 (light 02)
- Problem: Before the person has done anything, the page shows a triangle "No sandbox on this computer." and a shield
  "This project's own Claude settings are off until you trust them.", each with its own button. The list says "No
  tasks yet." It feels like a setup error rather than a welcome. The trust notice comes back at the moment it matters
  anyway ("/release Only in a trusted project", 04; "Trust..." on the skill, 37).
- Fix: flow. A) Keep a single quiet line for the sandbox ("Agents run without a sandbox here. Check setup"). Drop the
  trust banner until a task needs project settings. Replace "No tasks yet." with nothing, so the box is the
  invitation. B) Fold both into a dot on Settings and the Setup check. I recommend A: the sandbox fact matters before
  the first task, and the trust fact does not.
- Severity: medium

### ABB-7 "Coordinator" names four things on one screen

- Screens: 02, 03, 05
- Problem: The word "Coordinator" appears as the sidebar row, the page title, the author label above each reply, and
  the run-mode chip in the box ("Coordinator: Splits it among agents", next to "One agent", "In my folder" and
  "Research only"). A newcomer cannot tell whether the chip picks a person to talk to or a way of working.
- Fix: small. Rename the chip's first choice to a way of working ("Split it up" / "Splits it among agents"). Drop the
  "Coordinator" author label on the Coordinator's own page, where every reply is the Coordinator's.
- Severity: medium

### ABB-8 Good news is drawn in warning amber

- Screens: 12, 17, 27 (light 05, 08, 13)
- Problem: "Ready for review" and "Ready" use the same amber text as "Wants approval" even though their icon is a
  blue check. The list cannot be scanned for "done, look when you like" versus "blocked on me". In the light theme
  the amber dots turn dark brown, which reads as muddy or disabled rather than warm.
- Fix: small. Colour the text of Ready states in the same accent as their check icon, and keep amber for states that
  block work ("Wants approval", "Asks you"). In light, use a warmer amber for the dot token and check AA on the text.
- Severity: medium

### ABB-9 One part, three names

- Screens: 07, 11, 12
- Problem: The same part is "docs" in the list, "Write the docs notes." (with a full stop) in the header, and "Write
  the notes · Write the docs n..." in the popover. A non-expert cannot tell that these are one thing.
- Fix: small. Use one pattern everywhere: "Write the notes · docs". The header uses the short name with the parent
  as a link, and the agent's brief stays in the first bubble. Strip trailing full stops from titles.
- Severity: medium

### ABB-10 "Or answer in your words" is not an Ovra field

- Screens: 06
- Problem: Among capsule radios, the free-text field is a sharp grey rectangle with a hard border. Under it sits a line
  that belongs to nobody: "Same look as the system, no files to wait for. Meanwhile: fixing #10 to #14, spacing".
- Fix: small. Use the standard rounded input token for the field. Attribute the line ("Claude: ...") or attach it to
  the recommended option as its reason.
- Severity: low

### ABB-11 Side tabs show empty and unrelated panels to a newcomer

- Screens: 20, 22, 23
- Problem: Files shows "This task has not changed any files yet." over an orphan file-icon row and a floating "Open
  review" button; the review is called "Show changes" everywhere else. A README task shows a Simulator tab with
  "iPhone 16 iOS 18.2 Start", where Start is plain text. The tabs are icons only, with labels only when active.
- Fix: small. Remove the orphan icon row and rename "Open review" to "Show changes". Show Preview and Simulator only
  when the project has a dev server or an Xcode target, and make Start a button.
- Severity: low

### ABB-12 "This week" gamifies and contradicts itself

- Screens: 35
- Problem: "Kept 0 · Discarded 0 · Streak 1 day" right after the person kept (and undid) a part. The heat map has no
  day or month labels, and every file under "Changed most" is "1x". It is noise, not delight.
- Fix: small. Drop Streak, label the heat map's weeks, and hide "Changed most" when all counts are equal. Count an
  undone keep as neither kept nor discarded, but say so.
- Severity: low

## Stripe - verdict

The copy is often careful and honest ("Nothing is uploaded.", "Off after 7 days without a phone"), and the Access
pane tries to state exact consequences. Precision breaks where numbers and states are shown in several places: counts
disagree, a summary keeps a state that was undone, and one risk has five severities. Settings has grown by accretion
rather than by information architecture.

### STR-1 Counts that disagree on the same screen

- Screens: 11 to 17, 29, 36, 39 to 50
- Problem: The top bar says "Needs you · 6" while a banner says "1 approval waits". The pill goes from 5 to 6 when a
  part becomes Ready (11 to 12), from 6 to 5 after Keep, and back to 6 after Undo (14, 16). Nothing on screen says
  whether it counts tasks, parts, approvals, reviews or questions. A number without a unit cannot be trusted.
- Fix: flow. A) Count one unit everywhere, decisions waiting, and use that same number in the banner ("6 wait for
  you · Show"); a tooltip on the pill breaks it down ("2 approvals · 3 reviews · 1 question"). B) The pill counts
  tasks, and the banner is suppressed while Settings is open. I recommend A: one unit, one number, explained on hover.
- Severity: high

### STR-2 The access level you pick can silently do nothing

- Screens: 41, 42
- Problem: "New tasks in shop-app start with" offers Ask first, Edit files, Work alone and Full access as live radios.
  Lower down, "Levels in shop-app: Off. Every task asks before each change, as at Ask first, whatever its level."
  overrides that choice. A person can select Full access and nothing tells them it has no effect. Toggles here sit on
  the left, while every other pane puts them on the right (43 to 45).
- Fix: small. Put the Levels toggle first. While it is off, show the radios disabled with one line: "Without a sandbox
  every task asks first. Turn on Levels to choose." Move the toggles to the right. This is security copy and makes
  the rule clearer without loosening it, so it needs the reviewer agent, not the owner.
- Severity: high

### STR-3 The split-task summary states a past that was undone, in broken grammar

- Screens: 27, 32, 38
- Problem: After Keep and then Undo on docs (14, 16), the lead's notice still says "You kept docs". It also says
  "Parts tests and lint asked for review and ended its turn" ("its" should be "their") and "Part docs asked...". The
  line joins five clauses with " · ", so a status read like a log is also wrong about the current state.
- Fix: small. Build the line from the current state rather than from history ("docs: ready again after Undo" or no
  clause at all), fix the plural, and split overlap warnings from progress notes (see ABB-2). Cause:
  `ui/src/agents/steps.ts` `notesLabel` and its plural helper `sentence`.
- Severity: high

### STR-4 One fact ("no sandbox") at five severities and in five wordings

- Screens: 02, 08, 33, 36, 41, 49
- Problem: The same condition is an amber triangle banner "No sandbox on this computer." (02), a brown filled bar "No
  sandbox: the agent can change anything you can." (36), a red error X under "Fix to start tasks" (49), an amber log
  row "Agent started without a sandbox" repeated four times (33), and a grey line in each request (08). "Fix to start
  tasks" is also false, because tasks did start. Calibrated risk language needs one level for one risk.
- Fix: small. Use one canonical sentence ("No sandbox: agents can change anything you can.") at one severity
  (warning, amber) everywhere. Rename the 49 heading to "Recommended" when tasks can still start (the `ready` branch
  in `ui/src/settings/SetupPane.svelte`). Log the fact once per task.
- Severity: medium

### STR-5 The Activity log is a table without columns

- Screens: 33 (dark and light)
- Problem: There are no column headers. Times appear only on some rows (23:42, 23:41, then blank). The actor ("lint",
  "tests", "Coordinator") sits in a right column at a different x than the time, and is missing on some rows.
  Question rows dump raw text: "Option 1: Light only (recommended). Leads to: Ready now Option 2: Light and dark.
  Leads to: A...". "You undid the keep" uses a lowercase noun for a button name. An audit record has to be readable
  line by line.
- Fix: small. Use fixed columns Time | Part | Event, with tabular figures and a time on every row. Collapse repeated
  sandbox rows. Show questions as "Asked: Dark screenshots too, or light only? · Answered: Light only". Write "You
  undid Keep".
- Severity: medium

### STR-6 Step summaries that count wrong or say the same thing three times

- Screens: 12, 18
- Problem: "Ran 1 command, 1 not done yet" (18) reads as if two commands ran; the pending item is an edit. On 12 the
  same change is "Edited 1 file, used 1 tool +1 -0" (where the tool was the edit), then "1 file changed." above the
  bar, then a "1" badge on the side button.
- Fix: small. Write "Ran 1 command · 1 change waits for you". Do not count the edit tool as a separate tool. Drop
  "1 file changed." from the bar when the step line already gives it.
- Severity: medium

### STR-7 The same diff renders two different ways

- Screens: 13 vs 14
- Problem: Before Keep, NOTES.md shows as a rounded green pill with a stray "(" at its left edge and no file header.
  After Keep it is a classic hunk with "@@ -0,0 +1 @@", a "new" badge and "1 file changed, +1 -0". What the person
  approved does not look like what they reviewed.
- Fix: small. Use one diff component in both states. Hide the hunk header from non-developers and show "New file"
  instead.
- Severity: medium

### STR-8 Settings information architecture: scope and duplicates

- Screens: 39, 40, 41, 43, 44
- Problem: Settings that apply to this project are buried at the bottom of General ("This project · shop-app >
  Servers, Copies"), while Access mixes project rows ("Levels in shop-app") with global ones. The model is set in two
  places: Agents "Model and effort: Auto" and Extras "Choose the model" (a toggle). "Archive finished tasks: After a
  day" and "Finished tasks to keep in the list: 20" govern the same thing in two ways.
- Fix: flow. A) Add a "This project" pane to the left nav (Servers, Copies, Levels, Saved answers, Project's own agent
  settings); every other pane is global. B) Put a scope switch (All projects / shop-app) at the top of each pane. I
  recommend A: it is simpler, and nothing in a pane ever changes scope. In both cases, merge the two model settings
  into one row and keep a single archive rule.
- Severity: medium

### STR-9 The task "..." menu mixes consequences

- Screens: 15, 09
- Problem: Twelve items in one list: decisions (Undo Keep, Commit...), an external action ("Upload and open a pull
  request..." with no remote or branch named), access, details and export. "Archive" is red as if destructive,
  although it can be undone.
- Fix: small. Group the menu as Decision (Undo Keep, Commit..., "Open a pull request on origin..."), Task (Access,
  Details, What it did without asking, Rename), and Export. Show Archive in the default colour.
- Severity: medium

### STR-10 Header metadata mixes status and place

- Screens: 08, 18, 19 (light)
- Problem: "Wants approval · waiting under 1 min In your folder" uses "·" in one place and a double space in another,
  and colours the location amber as if it were a status. After the task ends, the line reads "No changes In your
  folder".
- Fix: small. Colour only the status. Show the location in neutral grey after the same "·" separator: "Wants approval
  · under 1 min · In your folder".
- Severity: low

### STR-11 One kind of data, several kinds of control

- Screens: 39, 43, 44, 47, 50
- Problem: Numbers are text fields in some rows ("Agents at once 3", "Research agents at once 2", "Text size 13.5")
  and a dropdown in another ("Finished tasks to keep 20"). Booleans are right-side toggles, left-side toggles (41) or
  checkboxes ("Indent with spaces" 47, "Let my phones connect" 50). "Light or dark: Follows your system" and "System
  notifications: Blocked" are values with no affordance or action. "0 turns research off" uses a number as a switch.
- Fix: small. Use steppers for numbers and right-side toggles for every boolean. Make "Light or dark" a three-way
  segmented control. "Blocked" gets an "Open system settings" link.
- Severity: low

### STR-12 Labels that are not exact

- Screens: 01, 29, 43
- Problem: "Billed to your own account." does not say which account (Claude plan or API key), and ADR 0006 asks
  Ovra to show where usage is billed. The palette's placeholder "Search files, or type > for commands" does not match
  the top bar's "Search or run". "Keep changes: After I review them" (Agents) does not say what the other choice does.
- Fix: small. Write "Billed to your Claude plan" or "Billed to your API key", whichever is true. Use one name for the
  search field. Write the Keep setting as "Keep changes: Only after I review" and give the other option a full
  sentence in its menu.
- Severity: low
