# Iryna, the programming teacher: people round

Build: `main` 319269d, headless, Chromium (Playwright), scripted fake agent.
Viewports: 1280x720 (a common projector), 1024x768 (an older projector),
853x480 (1280x720 at 150% browser zoom), 1440x900 for the first look.
Scope: first screen, giving a task (Coordinator, In my folder), requests
(Allow once, Deny, Deny and explain, Always allow), following progress,
Stop, review of a split task (Show changes, Keep, Undo, Ask for changes,
Discard), the Coordinator page, the side (Changes, Files, Terminal, Preview,
Activity; Side and Half), Settings (General, Access, Agents, Extras,
Devices), the access menu, the palette (Ctrl+K), Archive, Earlier tasks,
coming back after a reload. Fixtures: `small`.

Ten script runs; screenshots of the top findings are in
`/mnt/project-files/ovra/ux-people/teacher/`.

## Summary

Iryna can show "ask, watch, approve, review" once: the request card is
clear, Allow is armed only after a short pause (no accidental click), Keep
has an Undo and Full access and Discard ask before they act. The demo
breaks on the second round: a finished "In my folder" task still holds the
folder, so the next student cannot start one until someone finds Archive
in the "..." menu. The split task talks to the class in Ovra's internal
words ("Worker docs asked for review and ended its turn", "subtask", "the
coordinator knows"), the step list says "Edited 1 file" while Claude is
still asking whether it may edit, and toasts pop up about the very task on
the projector. There is no way to make the whole window bigger in the app;
row statuses are 12 px.

## Findings

### TCH-1 major: A finished "In my folder" task blocks the next one, and the screen says it still "works" there

- **Area:** ui/src/home (`new-task.svelte.ts`, `placeBlocker`), ui/src/centre
- **Steps:** 1. Choose How it runs > In my folder, start "Alpha fix typo".
  2. Answer the request (Allow once, Deny, or Deny and explain); the task
  ends its turn and its row says "No changes" or "Stopped". 3. Back on the
  Coordinator, a student chooses In my folder again and types "Bravo fix
  typo".
- **Expected:** a task that finished its turn no longer stands in the way,
  or the box says what to do in one click ("End Alpha fix typo and start").
- **Actual:** Start is disabled and the box says `"Alpha fix typo" works in
  your folder. One task at a time works there.` with "Open it". The task is
  not working; to free the folder you open it, open "...", and choose
  Archive (the word "End task" exists nowhere). Ctrl+Enter does nothing
  and gives no other sign. (`tch1-folder-blocked-by-finished-task.png`)
- **Why it matters for Iryna:** the lesson is "each student asks Claude one
  thing in the class project". The second student is stuck in front of
  the class on a sentence that is not true ("works"), and the way out is
  three clicks into a menu whose item (Archive) sounds like filing, not
  freeing the folder.
- **Suggested fix:** two options. (a) Treat a direct task whose turn ended
  with "No changes" or "Stopped" as not holding the folder; only a working
  task or one whose changes wait for Keep / Undo holds it. (b) Keep the
  rule but say it truthfully and act in one click: `"Alpha fix typo" still
  holds your folder.` with a button "End it and start".
- **Size:** flow change

### TCH-2 major: A split task speaks in internal words: Worker, subtask, coordinator, "ended its turn" (still open, concept-c #2)

- **Area:** ui/src/agents (`steps.ts`, `personWords`, `notesLabel`), crates/core/src/orchestration (`overlap.rs`, `tasks.rs` note texts)
- **Steps:** 1. Start "Write notes for the docs, tests and lint" from the
  Coordinator (default way). 2. Open the task. 3. Click "Review lint".
- **Expected:** the person's words from the glossary: parts, Claude, the
  Coordinator; nothing written for an agent.
- **Actual:** the parent shows `Worker docs asked for review and ended its
  turn`, `Started worker lint`, `Workers docs and tests asked for review
  and ended its turn`, `Used 2 tools`. The lint part shows an Ovra note
  meant for the agent: `Worker tests of your task also changed NOTES.md.
  Leave these files to it unless your subtask needs them; the coordinator
  knows`. A setup failure toast would say `setup failed for 2 workers`
  (`notify/agent-events.ts`). The capitalised "Worker" escapes
  `personWords` when it comes through the overlap path, and the note in the
  part is not translated at all. (`tch2-parent-worker-words.png`,
  `tch2-part-agent-note.png`)
- **Why it matters for Iryna:** she has just taught "a task, split into
  parts". Now she must explain "worker", "subtask", "turn" and "tools",
  three of them retired words, and a sentence addressed to someone else.
- **Suggested fix:** run every note line (also the overlap lines and the
  notes shown in a part) through `personWords`; hide notes addressed to an
  agent ("Leave these files to it...") from the person or replace them
  with one line "tests changed NOTES.md too"; say "Started lint" and
  "lint is ready for review"; "setup failed for 2 parts".
- **Size:** small fix

### TCH-3 major: The step list says "Edited 1 file" while Claude is still asking whether it may edit

- **Area:** ui/src/agents (`steps.ts`, the burst summary), ui/src/centre
- **Steps:** 1. Start "Fix the typo in the readme" In my folder.
  2. Look at the conversation while the request "Wants to change a file"
  is on screen.
- **Expected:** the pending step reads as a wish ("Wants to edit
  README.md") and is not counted until it is allowed.
- **Actual:** above the request the fold says `Edited 1 file, ran 1
  command +1 −1` and lists `Edit README.md +1 −1`, in the same past tense
  as `Ran ls -la`. After Deny it turns into `Ran 1 command, 1 denied`.
  (`tch3-edited-before-allowed-and-toast.png`)
- **Why it matters for Iryna:** the whole point of the demo is "Claude
  asks before it touches your files". A student reads "Edited" and says
  it already did it; she cannot show the difference between asking and
  doing.
- **Suggested fix:** a tool call with an open request is shown as
  "Wants to edit README.md" (the request's colour), left out of the
  "Edited N files" count and the +/− totals until it is allowed; after a
  Deny, "Denied: edit README.md".
- **Size:** small fix

### TCH-4 major: No way to make the window bigger for a projector; row statuses are 12 px

- **Area:** ui/src/settings (`GeneralPane.svelte`, Look), ui/src/shell, app/ (webview zoom)
- **Steps:** 1. Open Settings > General > Look. 2. Search Settings for
  "text size". 3. Press Ctrl+K and type "zoom" or "bigger".
- **Expected:** one "Text size" (or zoom) for the whole window, as in
  most IDEs a teacher has used for class (Ctrl+= / Ctrl+-).
- **Actual:** Look has only "Light or dark". "Text size" is in Settings >
  Editor and only changes file text; the palette offers "Zoom in file
  text" and nothing for the window. The menu's "Zoom" item maximises the
  window. Measured at 1280x720: row statuses ("Ready", "Ready for review",
  "Wants approval") 12 px, section headings 12 px, the access chip and the
  dock line 14 px, conversation text 15 px, task title 16 px. In the
  browser, 150% zoom works but the access menu then runs off the bottom
  (its last option and "Full access" text are cut at 853x480).
  (`tch5-settings-no-text-size.png`)
- **Why it matters for Iryna:** the back rows cannot read 12 px statuses
  on a projector, and statuses are what she points at ("see, it Wants
  approval").
- **Suggested fix:** a "Text size" control under General > Look (100,
  125, 150%) that scales the root and is bound to Ctrl+= / Ctrl+- /
  Ctrl+0 when no file editor has focus; check that menus and popovers
  scroll inside at 150% on 1280x720.
- **Size:** flow change

### TCH-5 minor: Toasts pop up about the task already on the projector

- **Area:** ui/src/notify (`agent-events.ts`)
- **Steps:** 1. Open a folder task; its request arrives. 2. In a split
  task, Keep the docs part. 3. Deny a request in a folder task.
- **Expected:** no toast for the task in view; the screen already says it.
- **Actual:** with the request card on screen a toast says `Fix the typo
  in the readme needs you: Edit README.md · Show`; right after Keep a
  five-line toast `Write notes for the docs, tests and lint: 2 changes to
  review · Review` lies over the list (about 7 s); after Deny the toast
  says `... is done.` while the row says "No changes". Two toasts stack
  when two tasks finish. (`tch3-edited-before-allowed-and-toast.png`)
- **Why it matters for Iryna:** "calm screens, no surprise popups". Every
  toast pulls the class's eyes to the corner while she narrates the
  centre, and "is done" after a Deny contradicts what she just said.
- **Suggested fix:** skip a task's toast while that task (or its parent,
  for a part) is the open one and the window has focus; after a Deny or
  with no changes, say nothing or use the row's word ("No changes").
- **Size:** small fix

### TCH-6 minor: Always allow and the line under every request cannot be explained to beginners

- **Area:** ui/src/approvals (`ApprovalBox.svelte`; security-sensitive wording, reviewer needed)
- **Steps:** 1. Start a folder task. 2. On "Wants to change a file", a
  student clicks "Always allow README.md in this project".
- **Expected:** one plain sentence about what changes and how to take it
  back, then the button.
- **Actual:** every request card says `Not contained: a saved rule runs
  with your access.` After the click: `Nothing contains it on this
  computer. Saved answers also let this project's other auto and folder
  rules count here, for every task, without asking.` and the button `Turn
  on saved answers on this computer and allow`. Settings > Access repeats
  "Levels on this computer", "Nothing contains what an allowed command
  then does". (`tch7-always-allow-optin.png`)
- **Why it matters for Iryna:** the safe default works (the opt-in stops
  the student), but she cannot say in one line what "contained", "auto
  and folder rules" or "saved answers" mean, so she tells the class to
  ignore it, which is the opposite of the lesson.
- **Suggested fix:** under the request: "No sandbox here: what you allow
  runs as you." Opt-in: "From now on Claude changes README.md in this
  project without asking, in every task. Take it back in Settings >
  Access." Button: "Always allow".
- **Size:** small fix

### TCH-7 minor: The same idea has several names on one screen

- **Area:** ui/src/approvals, ui/src/list, ui/src/centre, ui/src/coordinator, ui/src/notify
- **Steps:** walk the flows above at 1280x720 and read the words aloud.
- **Expected:** one word per idea (glossary, "Say each thing once").
- **Actual:**
  - Who works: "Claude" (conversation), "the agent" (dock placeholder
    `Message the agent, or ! to run a command`, `Send to the agent`, `Why
    not? The agent reads it.`), "agents" (first screen, How it runs
    menu, Settings).
  - Allowing: status "Wants approval", button "Allow once" (retired in
    the glossary's main table), toast "needs you".
  - Ready: "Ready for review" (parent row), "Ready" (part rows), "These
    wait for you", "3 parts wait for review", "2 changes to review".
  - Copies: the How it runs menu says One agent `Works alone in its own
    copy` (`own copy` is retired; say "Separate copy").
  - A part is "docs" in the list and "Write the docs notes." in its own
    header, with no link back to its task.
- **Why it matters for Iryna:** "Are the words the same everywhere?" is
  her first check; each pair is one more thing a beginner asks about.
- **Suggested fix:** "Claude" wherever a person reads it ("Message
  Claude", "Send to Claude", "Claude reads it"); "Allow" instead of
  "Allow once" (or update the glossary); "Separate copy" in the menu; a
  part's header shows its list name with the task's name beside it.
- **Size:** small fix

### TCH-8 minor: The split parent says "In your folder" after the Coordinator promised a separate copy

- **Area:** ui/src/centre (task header), ui/src/coordinator
- **Steps:** 1. Start a task from the Coordinator (default way). 2. Open it.
- **Expected:** the parent says where its parts work ("Separate copies")
  or says nothing about place.
- **Actual:** the Coordinator says `I ... start a task, in a separate
  copy, for real work.`; the opened task's header says `In your folder`
  in the warm colour and `Edit files`. (`tch2-parent-worker-words.png`)
- **Why it matters for Iryna:** "your folder is safe until you Keep" is
  her main safety message; the header tells the class the opposite.
- **Suggested fix:** for a split task show "Separate copies" (or nothing),
  since the parent itself does not edit the folder.
- **Size:** small fix

### TCH-9 minor: Ending a task is "Archive" in a menu, with no Undo, and the list then says "No tasks yet"

- **Area:** ui/src/centre (task "..." menu), ui/src/list (still open, concept-c #20)
- **Steps:** 1. Open a finished folder task. 2. "..." > Archive.
- **Expected:** a word a student understands ("End task"), an Undo line,
  and the list saying where the task went.
- **Actual:** the task disappears at once, no Undo; the list reads `No
  tasks yet.` although the class just did one (it is under Earlier
  tasks); the old toast `Charlie fix typo is done.` stays. The side stays
  open and switches to the project's Changes with a "Commit 2 files" box.
- **Why it matters for Iryna:** "a beginner can undo any mistake"; a
  student who archives the wrong task loses it from view with no way back
  on screen.
- **Suggested fix:** an Undo line after Archive ("Archived. Undo"); the
  empty list says "No tasks. Earlier tasks has 1."; close the side when
  its task goes.
- **Size:** small fix

### TCH-10 minor: Undo after Keep sits far from Keep, and a line explains where it is

- **Area:** ui/src/review (`open-review.svelte.ts`, `DecisionBar.svelte`)
- **Steps:** 1. Open a ready part, Show changes, Keep changes (bottom
  right).
- **Expected:** Undo where the student's pointer is.
- **Actual:** the dock says `Kept. Undo is beside "Kept" at the top.` and
  Undo is a small text button in the header row, about 550 px away. It
  works (the part returns to Ready).
- **Why it matters for Iryna:** she wants to show "you can always take it
  back" in one move; a sentence that gives directions to a button is a
  sign the button is in the wrong place.
- **Suggested fix:** put "Undo" in the dock line after Keep ("Kept. Undo")
  and keep the header mark.
- **Size:** small fix

### TCH-11 polish: Small things a class asks about

- **Area:** ui/src/list, ui/src/side, ui/src/centre
- **Steps / Actual:**
  - After a task ends with "No changes", the list keeps the heading
    "Needs you" over it while the top bar's count is gone; after a reload
    the same state reads "Nothing needs you".
  - The parent's button is "Review lint" (the last part), not the first
    (docs); the class reads top to bottom.
  - Side tabs are icons; only the open one has a name, so "click
    Terminal" needs pointing.
  - At 1024x768 the project chip reads "demo-a..." and the branch "m".
- **Expected:** headings that match the rows; review in list order; tab
  names visible at Half; full names in the top bar at 1024.
- **Why it matters for Iryna:** each one costs a sentence of narration.
- **Suggested fix:** as above.
- **Size:** small fix

## What worked well

- The How it runs menu resets to Coordinator after each start (concept-c
  #1 fixed); the box keeps an unstartable draft ("Draft kept").
- Allow once is disabled for a moment after a request appears: a student
  cannot allow by a stray click.
- Deny and explain puts the focus in "Why not?" at once; Cancel is next to it.
- Full access asks with a clear warning ("Discard cannot undo what it
  changes outside its copy") before it applies; Discard asks "Discard for
  good" and says it cannot be undone.
- Keep needs Show changes first, and the summary ("What was done", "Checked")
  is short and readable.
- Keep and Undo work and say what happened ("Undone. The changes wait for
  your decision again.").
- Coming back after a reload restores the list and the Coordinator page
  with nothing lost.
