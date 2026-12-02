# Product manager (Ihor, does not code): people

Build: `main` 319269d, headless, Playwright Chromium, 1440x900, light theme,
scripted fake agent. Scope: the list window end to end: first screen, give a
task (Coordinator, One agent, In my folder), answer requests (Allow once,
Deny and explain, Always allow), review (Show changes, Explain in plain
words, Keep, Undo, Discard, Bring in), split task with parts, Coordinator
page, side panel (Changes, Your project, Full), Settings (all five panes),
palette, coming back after a reload. Fixtures: `small`. 12 script runs.

## Summary

Ihor can give a task in plain words and, for a single "One agent" task,
reach Keep in four clicks with an honest "Keep adds these changes to your
project. Nothing is uploaded." line. He loses the thread the moment a task
is split (worker/subtask/merge words, "Bring in project changes" as the main
button, parts that end up with "No changes" while the list says Ready) and
after Keep: the only answer to "where is my change now?" is a git panel
with M/U letters and "Commit 3 files", and Undo of a Keep disappears without
a word as soon as he decides any other task. It feels safe for one small
change at a time and unsafe for anything the Coordinator splits.

## Findings

### PM-1 major: Undo of a Keep disappears silently after deciding any other task

- **Area:** `crates/core/src/orchestration/review.rs` (`end_other_keeps`), `ui/src/review` (`UndoDecision.svelte`)
- **Steps:** 1. How it runs > One agent; start "Change the pricing button text"; start "Change the footer copyright year". 2. Open the pricing task, Show changes, Keep changes: header says "Kept · Undo". 3. Open the footer task, Discard > Discard for good. 4. Open the pricing task again.
- **Expected:** Undo still there, or a line saying why it is gone and what to do instead ("Undo ended when you decided another task. Ask an agent to take it back.").
- **Actual:** Header says "Kept" with no Undo and no explanation (`pm-3-undo-gone.png`, out-12). By design a later decision in the project ends every earlier Keep's undo. A plain reload keeps Undo (checked, out-11), so the loss is tied to the second decision, which Ihor cannot guess.
- **Why it matters for Ihor:** "After Keep: how to undo?" is one of his three questions. He decides tasks in a row; the first one he regrets is no longer undoable and the app never said that it would be.
- **Suggested fix:** Either (a) keep Undo per Keep while the kept files were not touched since (the core already checks this for direct keeps), or (b) when a decision ends another Keep's undo, say so once in that decision's toast ("Undo for 'Change the pricing button text' ended") and leave a "Take it back…" item in the kept task's menu that starts a task to revert it.
- **Size:** flow change

### PM-2 major: "Where is my change now?" is answered only by a git panel

- **Area:** `ui/src/side` (Your project scope), `ui/src/review` (kept line)
- **Steps:** 1. Keep a One agent task. 2. Read the dock: "Kept. Undo is beside "Kept" at the top." 3. In the side, pick Project (or open Files on the Coordinator page).
- **Expected:** A plain line on the kept task: "Now in your project folder demo-app. Not uploaded. Not yet saved in the project's history." with the file names he can open.
- **Actual:** The kept line only says where Undo is. The Project view shows "main", "Ask agent", "3 changed files main.rs M, NOTES.md U, new_module.rs U", a "Describe your change" box and a disabled "Commit 3 files" button (`pm-4-where-is-my-change.png`, out-9). His change is mixed with files he never asked for, marked with letters, and "Commit" suggests he still has to do something to make it stick.
- **Why it matters for Ihor:** He cannot tell whether his copy change is live, saved or lost, nor whether pressing Commit is required or dangerous. He will ping the developer, which is what Ovra was set up to avoid.
- **Suggested fix:** Replace "Kept. Undo is beside "Kept" at the top." with where the change went (folder name, uploaded or not) and keep Undo where it is; in the Project scope, label the letters ("changed", "new") and put a one-line tooltip on Commit ("Saves these files in the project's history; optional"). Option: hide the commit box behind the menu unless Settings > General asks for it.
- **Size:** small fix (the kept line, the letter labels); flow change if the commit box moves

### PM-3 major: A split task asks him to choose between "Keep anyway" and "Bring in project changes" with no plain reason (still open, concept-c #2)

- **Area:** `ui/src/review` (decision bar), core notice texts in `crates/core/src/orchestration`
- **Steps:** 1. Start "Change the button text on the pricing page to 'Start free trial'" with the default Coordinator. 2. Open the task, Review lint, Keep changes. 3. Back to the task, Review tests.
- **Expected:** One clear next step, in words he knows: "Another part already changed NOTES.md. Keep both changes?" with one primary button.
- **Actual:** A beige box "Your project changed since this agent's copy was made, also in NOTES.md ... Keep would leave it out. Bring in your changes first to merge both." He did not change his project; the previous Keep did. The bar shows Discard, ..., Keep anyway, Ask for changes and a primary "Bring in project changes" that wraps to its own line under Discard (`pm-2-bring-in-four-buttons.png`, out-4). "Keep would leave it out" does not say what "it" is.
- **Why it matters for Ihor:** He gives up when two buttons look equally important; here there are four, and the primary one is a word ("bring in", "merge") he does not know.
- **Suggested fix:** (a) Do Bring in automatically when it merges cleanly and only stop when it cannot, or (b) one decision bar for the whole split task ("Keep all 3"), with parts opened only to look. Name the cause as "Part lint, which you kept, also changed NOTES.md".
- **Size:** flow change

### PM-4 major: After "Bring in project changes" a part says nothing to review while the list still says Ready

- **Area:** `ui/src/list`, `ui/src/centre` (header status), `ui/src/review`
- **Steps:** 1. As PM-3, then press Bring in project changes on the tests part. 2. Do the same for docs. 3. Open the parent task.
- **Expected:** The part says what happened ("Nothing left to keep: your project already has this change") and leaves Needs you; the list agrees with the header.
- **Actual:** The decision bar disappears, the side says "No changes to review.", the header still says "Ready for review", the list rows say "tests Ready", "docs Ready" and the parent "Ready for review", while the parent's header says "No changes" (`30b-after-bring-1.png`, `32-parent-final.png`, out-5). Partly a fake-agent effect (all parts wrote the same line, so merging left no difference), but the contradicting states are not.
- **Why it matters for Ihor:** "Is it done?" gets three different answers on one screen; he will press things at random or leave tasks hanging.
- **Suggested fix:** When a review ends empty after Bring in, close it as "No changes" with a one-line reason in the dock, and derive the row word from the same state as the header.
- **Size:** small fix

### PM-5 major: Developer and agent-to-agent words in the split task's conversation

- **Area:** `ui/src/agents` (`steps.ts`, `tool-results.ts`), `crates/core/src/orchestration/tasks.rs` and `overlap.rs` (notes for agents shown to the person)
- **Steps:** 1. Start any task with the default Coordinator. 2. Open the task, then open one of its parts.
- **Expected:** Plain words from the glossary: "Part docs is ready for review", "Started part lint", no notes meant for agents.
- **Actual:** The parent shows "Worker docs asked for review and ended its turn", "Started worker lint", "Used 2 tools", "3 parts changed NOTES.md. You can keep one version · Worker lint asked for review and ended its turn" (`pm-1-parent-worker-words.png`, out-3b). The part shows a note written for the agent: "Worker tests of your task also changed NOTES.md. Leave these files to it unless your subtask needs them; the coordinator knows" (`20-part-review.png`, out-3b). "Worker" and "subtask" are retired words (glossary, "Words in the UI").
- **Why it matters for Ihor:** He reads every word literally. "Leave these files to it" reads as an instruction to him; "ended its turn" sounds like a failure.
- **Suggested fix:** Map the Ovra notes to person-facing lines ("Part docs is ready", "Part lint started") and hide notes addressed to the agent (overlap notices) from the transcript, or show them as "Ovra told the part: ..." folded. Add the parent and part screens to `tests/e2e/specs/words.spec.ts`.
- **Size:** small fix

### PM-6 major: Split task header says "In your folder" under a Coordinator that promises a separate copy (still open, concept-c #1)

- **Area:** `ui/src/centre` (`TaskCentre.svelte`, `task-in-folder`)
- **Steps:** 1. Coordinator page reads "I ... start a task, in a separate copy, for real work." 2. Start a task with the default Coordinator. 3. Open it.
- **Expected:** The header says where the work lands in his terms, the same as the Coordinator promised ("Parts work in copies; your folder changes when you keep").
- **Actual:** Warm-coloured "In your folder" beside "Ready for review" on the parent (`11-open-task.png`, out-2), because the coordinating agent itself runs in the folder.
- **Why it matters for Ihor:** He thinks his live files already changed before he reviewed anything, which is exactly what he wanted to avoid.
- **Suggested fix:** Do not show "In your folder" on a Coordinator parent; show it only for tasks that edit the folder themselves.
- **Size:** small fix

### PM-7 minor: The request card's only plain-language line is about Always allow, and it is jargon

- **Area:** `ui/src/approvals` (`box.ts` `uncontainedLine`, `ApprovalBox.svelte`; security-sensitive, reviewer needed)
- **Steps:** 1. How it runs > In my folder; start "Fix the typo in the readme". 2. Read the request card.
- **Expected:** One sentence on what happens if he presses Allow once: "README.md in demo-app changes now; you can undo it when the task is done."
- **Actual:** "Wants to change a file in your folder demo-app", the diff, then "Not contained: a saved rule runs with your access." above Deny, Allow once and "Always allow README.md in this project" (`04-task-approval.png`, out-1). The sentence talks about a rule he has not chosen, with three words ("contained", "saved rule", "access") he cannot decode, and reads like a warning about Allow once.
- **Why it matters for Ihor:** "Is it safe to say yes?" is his main question at this moment; the card answers a different one.
- **Suggested fix:** Move the risk sentence into the Always allow press (it already has a first-press risk step for opt-in) and use the line for what Allow does, in plain words.
- **Size:** small fix

### PM-8 minor: "Explain in plain words" is hidden in "..." and leaves a "Stopped" task in his list

- **Area:** `ui/src/review` (More menu), `ui/src/list`
- **Steps:** 1. One agent task, Show changes. 2. Open the "..." beside Ask for changes: "Keep and commit…", "Upload and open a pull request…", "Explain in plain words". 3. Press Explain in plain words.
- **Expected:** The plain summary offered where he reads the change (in the summary at the top of Changes), and no extra task.
- **Actual:** The summary appears in the side, which is good, but a new row "Explain these changes in 1 file · Stopped" appears under "Needs you" in the list and stays (`pm-6-explain-hidden-stopped-task.png`, out-6). "Stopped" reads as a failure. The menu next to it offers "commit" and "pull request".
- **Why it matters for Ihor:** This is the one feature made for him and he would not find it; when he does, it adds a task that looks broken.
- **Suggested fix:** A visible "Explain" link in the "What was done" block; run the explainer without a list row (or archive it at once).
- **Size:** small fix

### PM-9 minor: Discard's question competes with a blue "Bring in project changes"

- **Area:** `ui/src/review` (decision bar)
- **Steps:** 1. Two One agent tasks; keep the first. 2. On the second, press Discard.
- **Expected:** While the question is open, only "Discard for good" and "Cancel".
- **Actual:** "Discard removes the changes from its copy. This cannot be undone." with a small "Discard for good", "Cancel" on its own line, a greyed Discard, and still active Keep anyway, Ask for changes and the blue primary "Bring in project changes" (`pm-5-discard-confirm.png`, out-10). "its copy" assumes he knows there is a copy.
- **Why it matters for Ihor:** An irreversible question next to the biggest button on the screen, which does something else.
- **Suggested fix:** Hide or disable the other actions while the Discard question is open; "This throws the change away. It cannot be undone."
- **Size:** small fix

### PM-10 minor: The list heading says "Needs you" over Kept, Discarded and No changes tasks

- **Area:** `ui/src/list`
- **Steps:** 1. Keep one task and discard another. 2. Look at the list without reloading.
- **Expected:** "Nothing needs you" (what the list shows after a reload) or the finished tasks under their own heading.
- **Actual:** "Needs you" heading above "Change the footer copyright… Discarded" and "Change the pricing button text Kept", while the top bar has no Needs you count (`pm-3-undo-gone.png`). Same with the "Fix the typo… No changes" task (`06-task-done.png`, out-1).
- **Why it matters for Ihor:** He reads the heading as a to-do and opens finished tasks looking for what he missed.
- **Suggested fix:** Change the heading as soon as the section is empty of waiting tasks, not only on reload ("settle in place" can keep the rows where they are).
- **Size:** small fix

### PM-11 minor: The sandbox warning sends him to sudo commands under "Fix to start tasks"

- **Area:** `ui/src/settings` (`SetupPane.svelte`), `ui/src/coordinator` (warning bar)
- **Steps:** 1. Open a project: "No sandbox on this computer. Check setup". 2. Press Check setup.
- **Expected:** What it means for him ("Agents can change any file you can; Ovra still asks first") and "Ask the person who set up Ovra to install bubblewrap".
- **Actual:** Heading "Fix to start tasks" (tasks start fine without it), "No sandbox: agents can change anything you can", three `sudo apt/dnf/pacman install bubblewrap` lines with Copy (`60-check-setup.png`, out-8). The warning stays on top of every Coordinator visit.
- **Why it matters for Ihor:** He cannot act on it, the heading says he cannot work, and the permanent bar makes every task feel unsafe.
- **Suggested fix:** Retitle to "Recommended" (or "Makes tasks safer"), add a "Send to your developer" copy of the instructions, and let the bar be dismissed for this computer once seen.
- **Size:** small fix

### PM-12 polish: Palette "undo" finds editor commands, not his last Keep (still open, concept-c #14)

- **Area:** `ui/src/palette`
- **Steps:** 1. Ctrl+K, type "undo".
- **Expected:** "Undo the last Keep" (or nothing) for the window he is in.
- **Actual:** "Files: Undo file operation", "Editor: Unfold at cursor", "Editor: Focus second editor group", "New task: undo" (`62-palette-undo.png`, out-8).
- **Why it matters for Ihor:** When Undo is missing from the task (PM-1) the palette is the next place he looks, and it offers a file operation he does not understand.
- **Suggested fix:** Add the review commands (Undo keep, Show changes, Keep) to the palette in the list window and hide editor commands there.
- **Size:** small fix

## What worked well

- The first screen and the Coordinator box: he typed a plain sentence and pressed Enter; nothing asked for a branch or a mode.
- "Keep adds these changes to your project. Nothing is uploaded." is the clearest sentence in the app for him; Keep stays hidden until Show changes for a single task, so he cannot keep blind.
- The diff in the request card and the narrow side reads as "- teh / + the" without hunk headers (the technical `@@ -0,0 +1 @@` view only shows after Keep, at Full).
- Deny and explain: one field, Cancel/Deny, and his words reached the agent (`permissions.answer` with his message, out-7).
- Undo right after Keep works and survives a reload when nothing else was decided (out-11).
- The How it runs menu says what each choice does in five words ("Changes your files; asks first", "Reads, changes nothing").
