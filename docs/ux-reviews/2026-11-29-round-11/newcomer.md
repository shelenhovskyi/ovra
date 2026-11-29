# Nadia, the newcomer: round 11

Build: f20c108 plus the disabled-button capsule in `ui/src/kit/buttons.css` (since landed as b2673db), headless, Playwright Chromium (build 1243), 1280x800 (one shot at 1024x700), light theme.
Scope: the new design (2026-11-29): the Tasks | Code switch, the grouped task list (Needs you / Working / Ready for review / Done) with status glyphs, the task in the centre, the compact approval card, the summary card and Keep/Discard bar inside the task, Settings (three groups, Safety with three levels), the start screen and New project. Fixtures: `small` (seeded and unseeded), `empty`. Scripted fake agent by default. Scripts in `/tmp/claude-0/ux-newcomer/s1.ts` .. `s15.ts`, shots and logs in `/tmp/claude-0/ux-newcomer/<script>/`.

How I reached Keep/Discard: the default agent does not write files, and `In this folder` has no review step. I picked "Separate copy" in the composer and started a task named "Checkpoint: …", which the fake agent plays by writing `one.txt` after one approval. "Write a README.md …" gave the Done/Checked/Left summary.

## Summary

Nadia gets through the whole journey with the mouse: open a folder, type a task, Start, Allow, see it finish. The first approval shows up 150 ms after Start, and the compact card reads well ("Run `ls -la` / List files / Deny / Allow"). She only reaches "review what changed → Keep" if she happens to pick "Separate copy" from a menu of four modes. The default "In this folder" ends at "Done" with nothing to review. The Safety page's middle level promises a separate copy that the composer never uses. After Keep or Discard the task does not say what happened. The rest is small noise that adds up on every screen: "Needs you" appears five times, "No sandbox" three times, there are two Keep bars, the Deny/Allow labels sit off-centre, and "Agents 2 of 3" counts tasks that have finished.

## Findings

### NEW-1 major: with the default mode there is nothing to review and no Keep/Discard; the journey stops at "Done"

- **Area:** ui/src/agents (composer modes, `TaskSummary.svelte`)
- **Steps:** 1. Open demo-app. The composer shows "In this folder" (default). 2. Type "Fix the typo in the README", press Start. 3. Allow `ls -la`, then Allow the edit of README.md.
- **Expected:** Once the task is done, the task shows what changed (files, diff) and how to undo it, like the summary card in Separate copy. "Review what changed" is the step the product promises ("agents do the work, you approve").
- **Actual:** The task ends with the header "Done", the step "Edited README.md +1 −1", "Claude: Done." and an "Archive" button (`s4/13-after-allow2.png`). There is no summary card, no diff, no Keep/Discard and no "undo all". The only undo is "Go back to here", which appears on hover over her own message. To see a Keep bar she has to open the mode menu and work out that "Separate copy · Works on a copy; you review" is the one with review (`s5/14-mode-menu.png`).
- **Why it matters for Nadia:** She was told she approves results. The default skips the result. She does not know that "In this folder" means "no review afterwards", and four modes before her first task is three too many.
- **Suggested fix:** Show the same summary card after a direct task: files changed, the diff, and one "Undo these changes" action that uses the checkpoint. Or start a project with no history in Separate copy, so the first task ends at Keep/Discard. Either way, cut the first-run menu to two plain choices ("Change my files, ask first" / "Work on a copy, I review").

### NEW-2 major: Safety "Ask before commands · Edits a separate copy without asking" does not change how tasks run

- **Area:** ui/src/settings (`SafetyPane.svelte`), ui/src/agents (composer default mode), ui/src/policy (`levels.ts`)
- **Steps:** 1. Ctrl+, > This project > Safety. 2. Choose "Ask before commands" ("Edits a separate copy without asking."). 3. Close Settings, type "Checkpoint: add one file", Start.
- **Expected:** The task works on a separate copy and does not ask before writing a file, as the level says. Or the composer shows that it does.
- **Actual:** The composer still says "In this folder" and, under it, "Changes your files; asks first." (`s12/42-level2-composer-typed.png`). The frame sent is `agents.start … "mode":"direct"`. The card asks "Write one.txt · In the project" (`s12/43-level2-write.png`). Settings and the composer describe two different behaviours, and the composer wins.
- **Why it matters for Nadia:** She reads every message literally. She picked the level that says "without asking", and the next thing she sees is a question. Now she trusts neither screen.
- **Suggested fix:** Make the level choose the composer's default mode (level 2 → Separate copy) and show it there ("Separate copy · set in Safety"). Or reword the level to describe only what it changes: "Ask before commands: in a separate copy, edits do not ask".

### NEW-3 major: after Keep or Discard the task does not say what happened, and the toast still says "Review" (owned by parallel thread: buttons after review)

- **Area:** ui/src/agents (`TaskSummary.svelte`), ui/src/notify
- **Steps:** 1. Separate copy, "Checkpoint: add a one.txt file", Allow. 2. Click "Keep changes". 3. In a fresh run, click "Discard…", then "Discard the changes".
- **Expected:** A line where the bar was: "Kept: 1 file added to your folder" / "Discarded: your folder is unchanged", plus one way to look back. The "done: 1 file changed · Review" toast goes away.
- **Actual:** The summary card simply disappears. The header still says "Done", the same word as before the decision (`s6/19-kept.png`). `one.txt` did land in her folder, and after Discard it did not, but the screen says neither. The toast "Checkpoint: add a one.txt file is done: 1 file changed. **Review**" stays after Keep and after Discard (`s6/19-kept.png`, `s7` "discarded" text). The Discard confirmation says "The changes leave the separate copy. Your folder is not touched." "Leave" reads as "are moved out", the opposite of what happens (`s7/24-discard-confirm.png`).
- **Why it matters for Nadia:** She cannot tell whether her click worked or what is in her folder now. A stale "Review" invites her to review something that is gone.
- **Suggested fix:** Replace the bar with a one-line result ("Kept 1 file" / "Discarded") and a status word other than plain "Done" ("Kept", "Discarded"). Dismiss or update the toast when the decision is made. Reword the confirmation: "Throw away these changes? Your folder stays as it is."

### NEW-4 minor: Deny and Allow labels are off-centre: an invisible key cap reserves space on the right

- **Area:** ui/src/approvals (`Approvals.svelte`, `kbd.off { visibility: hidden }`)
- **Steps:** 1. Start any task and wait for the card. 2. Look at Deny and Allow, or measure the label against the button.
- **Expected:** Labels centred, like Start and Send on the composer.
- **Actual:** The "N" and "Y" caps are hidden but still take up room, so each label has 17 px of padding on the left and 43 to 44 px on the right (`s4` log: `Deny N btn 962-1058 label 979-1014 padL 17 padR 44 ;; Allow Y btn 1066-1164 label 1083-1121 padL 17 padR 43`; visible in `s3/09-approval.png`). This is the "extra spacing on the buttons on the right" the owner asked about.
- **Why it matters for Nadia:** The two most important buttons in the app look broken. She never sees the caps, because they only show while the card has keyboard focus, which it does not get by default (NEW-5).
- **Suggested fix:** Keep the stable width but centre the label: put the cap in an absolutely positioned slot inside symmetric padding, or give both buttons a fixed min-width with the cap overlaid. Or drop the per-button caps and show the existing one-line hint "Y allows, N denies" under the card while it has focus.

### NEW-5 minor: pressing Y while a card waits types "y" into the reply box, and it is later sent as a message

- **Area:** ui/src/agents (reply box focus), ui/src/approvals
- **Steps:** 1. Start a task. When the card appears, focus is in "Add a message for later" (log: `focused: <textarea id="agent-reply" … placeholder="Add a message for later">`). 2. Press Y, as the hidden hint "Y allows" suggests. 3. Click Allow for both requests.
- **Expected:** Y allows, or does nothing.
- **Actual:** "y" goes into the box and "Send later" turns primary (`s4/12-after-allow1.png`). After the task ends, the box still holds "y" next to a primary "Send" (`s4/13-after-allow2.png`). One Enter later Claude gets the message "y".
- **Why it matters for Nadia:** She does not know about focus. A one-letter message to the agent is a small but confusing mistake.
- **Suggested fix:** When a request arrives and the reply box is empty, move focus to the card. Otherwise keep the box empty of single-key shortcuts and show "Click the card to use Y / N".

### NEW-6 minor: one waiting request is announced five times, in two words (owned by parallel thread: duplicate signals)

- **Area:** ui/src/shell (title bar), ui/src/agents (task list, task header)
- **Steps:** 1. Start a task and let it ask.
- **Expected:** One strong signal where she acts (the card), one quiet signal in the list.
- **Actual:** Title bar "1 needs you", group "Needs you 1", the row's brown dot, its status line "Needs you" and an "Approve" chip, the header "Needs you", then the card with "Allow" (`s3/09-approval.png`). The chip says "Approve" and the button says "Allow". After a Separate copy task finishes, the title bar still says "1 needs you" while the group says "Ready for review" and the row says "Done" plus a "Review" chip (`s5/17-finished.png`).
- **Why it matters for Nadia:** She counts the signals and wonders whether there are several things to do. Two words for one action make her look for an "Approve" button.
- **Suggested fix:** In the list, keep the glyph and one word per row. Drop the chip, or drop the status line, not both. Use "Allow" everywhere. Have the title-bar pill say what it counts ("1 to answer", "1 to review").

### NEW-7 minor: "No sandbox" three times per task, and it contradicts Setup check and "Separate copy" (owned by parallel thread: sandbox warnings)

- **Area:** ui/src/agents (task header), ui/src/approvals (risk chip), ui/src/settings (`SetupPane.svelte`)
- **Steps:** 1. Start any task. 2. Open Settings > Setup check.
- **Expected:** One plain statement, consistent with Setup check.
- **Actual:** The header says "No sandbox: the agent can change anything you can". The card has a "No sandbox" chip, and the card's screen-reader text says it twice more (`s3/09-approval.png`, text log). On the empty New task screen the same line sits under the panel title (`s6/21-new-task.png`). Setup check says "Sandbox · Agents run in a sandbox (bubblewrap, Landlock, seccomp)", followed by a 60-word list of gaps ("git config values that name project files, submodules added during a session…") (`s9/33-setupcheck.png`). In Separate copy it still says the agent "can change anything you can", next to "Works on a copy". This may partly be the fake agent reporting no sandbox, but the wording problem stands.
- **Why it matters for Nadia:** Three warnings she cannot act on teach her to ignore warnings. The contradiction with Setup check makes her think something is broken.
- **Suggested fix:** Say it once in the task header, with a link to Setup check. Drop the chip when the header already says it. In Setup check, move the gap list behind "What it does not cover".

### NEW-8 minor: two Keep bars, two file lists and two ways to ask for more (owned by parallel thread: the word "Review" / buttons after review)

- **Area:** ui/src/agents (`TaskSummary.svelte`, right Changes column), ui/src/inbox (Reviews)
- **Steps:** 1. Finish a Separate copy task. 2. Look at the task. 3. Click "In Reviews".
- **Expected:** One place to decide, and one way to ask Claude for more.
- **Actual:** The task shows a summary card with the file list and the bar "Keep changes · Discard… · Ask for changes · In Reviews", plus a right column "Changes 1 · one.txt +1 −0" with the same file (`s5/17-finished.png`). "Ask for changes" sits right above the "Ask a follow-up" box. "In Reviews" switches the whole screen to Code and opens a Reviews tab with a second, identical Keep/Discard/Ask bar beside the first (`s14/49-in-reviews.png`). At 1024 px the bar wraps to two lines.
- **Why it matters for Nadia:** Four buttons and a link for one decision, then the same buttons twice on one screen. She cannot tell which one counts.
- **Suggested fix:** Keep the decision in the task only: Keep (primary), Discard…, and maybe "Open diff". Use the reply box as the "ask for changes". Show the Changes column only when the card is collapsed, or merge the two.

### NEW-9 minor: "Agents 2 of 3" counts finished tasks as working

- **Area:** ui/src/agents (header counter), crates/core (what counts as running)
- **Steps:** 1. Finish a Separate copy task ("Checkpoint…"), then a second one ("Write a README.md…"). 2. Hover "2 of 3".
- **Expected:** "0 of 3", or no counter while nothing runs.
- **Actual:** Both tasks are in the "Done" group, yet the header says "Agents 2 of 3" with two filled bars. The tooltip says "Agents working in this project, of how many may" (`s7/26-readme-summary.png`). A direct task drops back to 0 when it finishes (`s4/13-after-allow2.png`), so the counter changes with the mode.
- **Why it matters for Nadia:** She thinks two agents are still running and, with the limit shown, worries that her next task will wait.
- **Suggested fix:** Count only running or waiting sessions. If an open copy really holds a slot, say so on the row ("Done · keeps a copy until you Keep or Discard").

### NEW-10 minor: a finished "In this folder" task blocks the next one until she archives it

- **Area:** ui/src/agents (composer), crates/core (`agents/requests.rs`, folder writer)
- **Steps:** 1. Start "Write a README.md again" in this folder and let it finish. 2. Click New task and type another task in this folder.
- **Expected:** The new task starts, or the old one lets go on its own once it is done.
- **Actual:** Start is disabled, and under the box it says '"Write a README.md again" still has this folder.' with an "Archive it" button (`s7/failure.png`). This is much better than round 10's "main checkout" error (the task is named and there is an action), but "still has this folder" is odd wording, and archiving a task she may want to read is the only way out.
- **Why it matters for Nadia:** Her second task in a row needs a chore she does not understand.
- **Suggested fix:** Release the folder when a direct task is Done with nothing pending, or offer "Start anyway (ends 'Write a README.md again')". Wording: "Another task is still open in this folder."

### NEW-11 minor: the warning badge says "Setup check found a problem" but not which one, and it comes and goes

- **Area:** ui/src/agents (`Attention.svelte`), ui/src/settings (`setup-check.ts`)
- **Steps:** 1. Open demo-app. 2. Click the amber "1" badge next to "Agents".
- **Expected:** The badge names the problem ("Claude did not answer the check"). Opening Setup check shows that problem.
- **Actual:** The menu says only "Setup check found a problem · Check setup" (`s3/06-warn-click.png`). It was there in 6 of my first 7 runs and missing in the later ones (`s9`, `s10`: "no badge after 8s"). Setup check, when I opened it, said "Everything Ovra needs is here." (`s9/33-setupcheck.png`). I could not catch the problem itself. It may be a check that times out while other reviewers load the machine.
- **Why it matters for Nadia:** An unnamed problem on her very first screen, which then disappears, makes her think the app is fragile.
- **Suggested fix:** Put the failing check's name and one-line reason in the badge menu. Do not raise the badge for a check that only timed out once: retry first.

### NEW-12 minor: Safety lists "Trust · Not trusted" for a project that has nothing to trust

- **Area:** ui/src/settings (`SafetyPane.svelte`, `TrustPane.svelte`)
- **Steps:** 1. Settings > Safety. 2. Click Trust.
- **Expected:** The row says "Nothing to trust" or is hidden.
- **Actual:** The row says "Not trusted" (`s9/32-safety.png`). The page then says "None: this project brings no Claude settings of its own." (`s10/38-composer-after-safety.png`).
- **Why it matters for Nadia:** "Not trusted" next to her own project sounds like an accusation or a fault to fix.
- **Suggested fix:** Show "None" when the project has no agent settings, "Not trusted" only when there are settings waiting.

### NEW-13 minor: Settings cannot be reached from the Tasks screen, and the header icons have no words

- **Area:** ui/src/shell (`TitleBar.svelte`, `Rail.svelte`), ui/src/agents (panel header)
- **Steps:** 1. Open demo-app (Tasks). 2. Look for Settings.
- **Expected:** A gear in the title bar, as on the start screen.
- **Actual:** The start screen has a gear (`s1/01-start.png`). On Tasks the title bar has only an unlabeled tray icon ("Reviews"), and the panel header has a cup ("Keep the computer awake"), a clock ("History") and a "+" ("New task"), all icon-only (`s3/09-approval.png`). The gear is only on the Code screen's rail. The panel is titled "Agents" while the switch above says "Tasks".
- **Why it matters for Nadia:** She uses the mouse, has never read the docs, and cannot find Settings, which is where Safety lives.
- **Suggested fix:** Put the gear in the title bar on both screens. Title the panel "Tasks". Move Keep awake out of the header (it is already in Settings > Agents).

### NEW-14 polish: the Separate copy card says "agent" and "In the agent's folder"

- **Area:** ui/src/approvals
- **Steps:** 1. Start a Separate copy task and let it ask to write a file.
- **Expected:** "In your separate copy".
- **Actual:** A lowercase eyebrow "agent" above "Write one.txt", then "In the agent's folder" (`s5/16-ask-0.png`). The step row uses a folder icon for writes and edits.
- **Suggested fix:** Hide the worker name when the task has a single worker. Say "In the separate copy". Use a file or pencil icon for Write and Edit.

### NEW-15 polish: the Done/Checked/Left summary is repeated as a run-on line right below it (owned by parallel thread: duplicate signals)

- **Area:** ui/src/agents (`Transcript.svelte`, `summary.ts`)
- **Steps:** 1. Start "Write a README.md for this project" (Separate copy).
- **Expected:** The summary card only. The three lines are taken out of the reply.
- **Actual:** The "Summary" card shows Done / Checked / Left, and the reply below says "Done: wrote README.md Checked: every command in it ran Left: Nothing" on one line (`s7/26-readme-summary.png`). Inside a "Done" task, a row labelled "Done" means "what was done", which is a third meaning of the word.
- **Suggested fix:** Strip the three lines from the reply once the card shows them. Rename the row to "Did".

### NEW-16 polish: the task list does not mark the open task, and indents some rows for no reason

- **Area:** ui/src/agents (task list rows)
- **Steps:** 1. Have a direct task and a Separate copy task in the list. 2. Open one.
- **Expected:** The open task's row is highlighted, and all rows line up.
- **Actual:** No row is highlighted (`s15/50-two-groups.png`). Separate copy tasks start 20 px further right than direct ones (glyphs at x≈54 vs 34, `s7/failure.png`), as if they were sub-tasks.
- **Suggested fix:** Give the open row the selected background and `aria-current`. Indent only real child tasks.

### NEW-17 polish: the same file counts differently in two places, and the toast covers Send

- **Area:** ui/src/agents, ui/src/notify
- **Steps:** 1. Finish "Checkpoint: add a one.txt file".
- **Expected:** One count. The toast clear of the composer.
- **Actual:** The step says "Wrote one.txt +2" and the summary says "+1 −0" for the same one-line file (`s5/17-finished.png`). The done toast sits over the composer's Send button (`s7/24-discard-confirm.png`, `s14/48-review-1024.png`).
- **Suggested fix:** Count lines the same way in both places (no extra line for the trailing newline). Place the toast above the composer, or at the top right.

### NEW-18 polish: start screen and New project leave her without a next step

- **Area:** ui/src/tree (`ProjectList.svelte`), ui/src/agents (empty task screen)
- **Steps:** 1. Start with no projects. 2. Type `~/demo-app/` in "Type a path instead". 3. Create a project with New project….
- **Expected:** `~` is understood. A new, empty project suggests a first task.
- **Actual:** `~/demo-app/` gives "Use the full path to a folder, for example /home/you/my-app." (`s2` text) instead of expanding it. When Claude is ready, the Claude card still offers "Check again / Set path…" (`s1/01-start.png`). The New project form keeps "Type a path instead" visible under it (`s13/44-newproj.png`). The new project opens on an empty "What should Claude do?" with no hint for an empty folder (`s13/45-newproj-badname.png`).
- **Suggested fix:** Expand a leading `~`. Hide "Check again / Set path…" behind the ready line. Hide "Type a path instead" while creating. In an empty project, offer two or three starter tasks under the box.

## What worked well

- The first approval appears 150 ms after Start, and the compact card reads in one glance: verb, command, one plain line, Deny/Allow. The edit card shows the actual `teh` → `the` change.
- The mode menu explains each choice in five words. Separate copy really leaves her folder alone until Keep (`one.txt` appeared only after Keep, never after Discard).
- The disabled-button capsule works: the disabled "Keep changes" while "Checking the changes…" and the disabled Start are clearly visible on white cards and the composer (`s14/48-review-1024.png`).
- Settings is calm: three groups, a search field, and Safety as one question with three answers. One Escape steps back from Trust to Safety, the next closes the window.
- The blocked-folder message now names the task and offers "Archive it" (round 10's NEW-1 is half fixed).
- The start screen is clear: one primary "Choose folder…", "New project…", and a typed path as a fallback.
