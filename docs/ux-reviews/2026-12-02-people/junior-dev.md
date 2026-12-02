# Sofia, the junior developer: people round

Build: `main` 319269d, headless, Playwright Chromium, 1440x900 and 1280x800, light.
Scope: first screen, giving a task (Coordinator, One agent, In my folder), requests
(Allow once, Deny, Deny and explain), review (Show changes, Keep, Undo, Keep and
commit, Ask for changes, Discard), a split task with parts, the side (Changes,
Files, Terminal, Preview, Activity), Settings, the palette, reload after a break.
Fixtures: `small` (a git repo on `main` with uncommitted changes of its own).
Seven script runs; screenshots in `/mnt/project-files/ovra/ux-people/junior-dev/`.

## Summary

Sofia could give a task, look at the diff, Keep it and Undo it, and Undo really
put her folder back each time (checked with `git status`). What cost her most is
not knowing where a change lives and why: a folder task showed another task's
file as its own change after she had denied its edit, a split task is labelled
"In your folder" while its parts work in copies, keeping one part turned the next
into "Bring in project changes", and the Keep line never says "branch main,
uncommitted". The agent's explanation is one click away but hidden in an
unlabelled "..." menu, and using it leaves a "Stopped" task in her list, so she
ends up less sure about her standup story than she should be.

## Findings

### JUN-1 major: a folder task claims another task's kept file as its own change

- **Area:** crates/core/src/orchestration (direct mode review against its baseline), ui/src/centre, ui/src/list
- **Steps:** 1. How it runs > In my folder, "Fix the greeting bug", Ctrl+Enter.
  2. On "Wants to change a file README.md" click Deny and explain..., type
  "Fix main.rs, not README", Deny. The task says "No changes". 3. Coordinator,
  How it runs > One agent, "Fix the null crash", start, open it, Show changes,
  Keep changes (it adds NOTES.md to her folder). 4. Look at the list, then reload.
- **Expected:** the folder task stays "No changes": its only edit was denied.
- **Actual:** right after step 3 the folder task's row turns to "Ready for
  review"; after a reload its side shows "Changes 1: NOTES.md" with "What was
  done: I will list the files, then fix the typo in README.md." and "This file
  was changed outside the agent too, so its parts are not discarded here: edit
  it yourself." The dock has no decision bar, only "Message to Claude", and the
  list heading above it says "Nothing needs you" (`jun1-phantom-review.png`).
  The denied step now reads "Edited 1 file, ran 1 command, 1 failed".
- **Why it matters for Sofia:** she denied the edit on purpose, and now the app
  says that agent changed a file she never saw it touch. She cannot tell which
  agent wrote NOTES.md, cannot Keep or Undo it from here, and would explain the
  wrong thing in standup.
- **Suggested fix:** a folder task's review counts only what happened in that
  folder while it ran, not later Keeps of other tasks. Alternatives: (a) Keep of
  a separate copy moves the baseline of each idle folder task forward for the
  paths it wrote; (b) a folder task's review lists only paths its own tool calls
  named, and leaves other differences to the side's Project view.
- **Size:** flow change

### JUN-2 major: a split task is labelled "In your folder" while its parts work in copies

- **Area:** ui/src/centre (`TaskCentre.svelte`, the `task-in-folder` mark)
- **Steps:** 1. Leave How it runs on Coordinator, type "Fix the login bug and add
  a test", Ctrl+Enter. 2. Open the task when it says "Ready for review".
- **Expected:** the header says where the work is: in separate copies, nothing
  in her folder until she keeps a part.
- **Actual:** the header shows "In your folder" in warm text, tooltip "This task
  changes your project folder itself, not a copy" (`jun2-parent-in-your-folder.png`).
  The Coordinator page above said "start a task, in a separate copy, for real work".
- **Why it matters for Sofia:** she is afraid of breaking `main`; the one word
  that tells her where the change lives says the opposite of the truth, on the
  task she was told is the safe default.
- **Suggested fix:** show the mark only for a task that edits the folder itself
  (a direct task without parts); a task with parts shows nothing, or
  "Parts in separate copies" in its tooltip.
- **Size:** small fix

### JUN-3 major: keeping one part turns the next into "Bring in project changes" (still open, concept-c #2)

- **Area:** ui/src/review (`DecisionBar.svelte`), ui/src/centre, core notice texts
- **Steps:** 1. Start the split task from JUN-2. 2. Open part "docs", Show
  changes, Keep changes. 3. Open part "tests".
- **Expected:** a line like "docs, which you just kept, also changed NOTES.md.
  Keep one version or combine them", with Keep still the obvious choice.
- **Actual:** a warm box "Your project changed since this agent's copy was
  made, also in NOTES.md ... Keep would leave it out. Bring in your changes first
  to merge both." The main button becomes "Bring in project changes" (wrapped to
  a second row), Keep is a quiet "Keep anyway" (`jun3-bring-in-after-own-keep.png`).
  Discard's question puts "Cancel" alone on a third row. The parent's
  conversation says "Three workers are on it", "Worker docs asked for review and
  ended its turn", "2 parts changed NOTES.md. You can keep one version".
- **Why it matters for Sofia:** she did nothing to "her project" except press
  Keep a minute ago; the box reads like someone else changed main. She does not
  know what "Bring in" does to her branch, so she stops and asks her lead.
- **Suggested fix:** Alternatives: (a) one decision bar on the parent ("Keep all
  3 parts") that applies the parts in order and asks only about the files they
  share; (b) keep the per-part bar but name the cause ("docs, kept just now, also
  wrote NOTES.md") and say what Bring in does ("puts docs' NOTES.md into this
  part's copy; your folder does not change"). Use "Claude" or "part", never
  "worker", in the parent's lines.
- **Size:** flow change

### JUN-4 major: the decision bar does not say what Keep does to her branch

- **Area:** ui/src/review (`decision.ts` `keepLine`, `DecisionBar.svelte`, ReviewMore)
- **Steps:** 1. One agent task, open it when Ready for review, Show changes.
  2. Read the line beside Keep; hover Keep changes. 3. Keep, then check
  `git status`. 4. Another task: "..." > Keep and commit..., Keep and commit.
- **Expected:** before she presses Keep: "Adds NOTES.md to main as an uncommitted
  change. Nothing is uploaded." The commit dialog names the branch and says Undo
  ends with the commit.
- **Actual:** the line says "Keep adds these changes to your project. Nothing is
  uploaded."; "(branch main)" is only in the tooltip of that truncated line.
  The Keep button's tooltip is just "Ctrl+Shift+K" (`jun4-keep-line.png`).
  After Keep the file is untracked on `main`; the result line says "Kept. Undo is
  beside "Kept" at the top." and nothing about git. "Keep and commit..." (hidden
  in the unlabelled "...") shows only "Commit message: Wrote NOTES.md." and
  commits straight onto `main` (`3c269e4 Wrote NOTES.md.`); the header then
  says "Kept" with no Undo and no word that Undo is gone.
- **Why it matters for Sofia:** "What does Keep do to my branch?" is her first
  question on every task; the answer exists in the code but not on the screen,
  and the commit path removes her safety net silently.
- **Suggested fix:** put the branch and "not committed" in the visible line (it
  is short at 1280 px too); make the Keep tooltip say the same sentence plus the
  key; in the commit dialog say "Commits to main. Undo is not possible after a
  commit."
- **Size:** small fix

### JUN-5 major: the agent's explanation is hidden in "..." and not beside the change

- **Area:** ui/src/review (ReviewMore, the review tab's summary), ui/src/centre
- **Steps:** 1. One agent task ready for review. 2. Read the centre. 3. Show
  changes. 4. Look for "why".
- **Expected:** what the agent did and why, in plain words, next to each file,
  without hunting.
- **Actual:** the centre shows only "Edited 1 file, used 1 tool +1 -0"; the
  agent's summary "Wrote NOTES.md." appears only in the side under "What was
  done" after Show changes. Per-file explanations exist ("Explain in plain
  words") but only in the decision bar's unlabelled "..." menu, next to "Keep and
  commit..." and "Upload and open a pull request..." (`jun5-explain-hidden-stopped-row.png`).
- **Why it matters for Sofia:** she must explain the fix in standup; she reads
  tooltips, but an icon-only "..." beside Discard looks like more dangerous
  actions, so she never opens it.
- **Suggested fix:** an "Explain in plain words" quiet button under "What was
  done" in the side, and the agent's summary line also in the centre above the
  decision bar.
- **Size:** small fix

### JUN-6 minor: "Explain in plain words" leaves a "Stopped" task in her list

- **Area:** ui/src/list, ui/src/review (how the explainer runs)
- **Steps:** 1. "..." > Explain in plain words on a ready task. 2. Look at the list.
- **Expected:** the explanation appears in the side; the list does not change.
- **Actual:** a new row "Explain these changes in 1 file - Stopped" appears
  under "Needs you" and stays after Keep (`jun5-explain-hidden-stopped-row.png`).
- **Why it matters for Sofia:** a grey "Stopped" task she did not start looks
  like something she broke; she clicks it to find out and loses her place.
- **Suggested fix:** run the explainer as a helper that is not listed (or hide
  it once its answer is shown), or call its row "Explanation" with status Done.
- **Size:** small fix

### JUN-7 minor: her "Deny and explain" reason is not shown anywhere

- **Area:** ui/src/centre (conversation), ui/src/approvals
- **Steps:** 1. In my folder task. 2. Deny and explain..., type "Fix main.rs, not
  README", Deny. 3. Expand "Ran 1 command, 1 denied". 4. Reload.
- **Expected:** her words under the denied step ("You: Fix main.rs, not README"),
  so she can see what she told the agent.
- **Actual:** the step reads "Edit README.md Denied" with no reason
  (`jun7-deny-reason-lost.png`); the reason went only to the agent
  (`permissions.answer ... "message":"Fix main.rs, not README"`). After the
  reload the same step counts as "1 failed".
- **Why it matters for Sofia:** she cannot check later what she asked for, and
  "failed" suggests the agent broke, not that she said no.
- **Suggested fix:** show the reason under the denied step; count it as
  "denied" after a reload too.
- **Size:** small fix

### JUN-8 minor: the list heading says "Needs you" over tasks that need nothing, and the other way round

- **Area:** ui/src/list (`List.svelte`)
- **Steps:** 1. Finish an In my folder task with no changes (or Keep a task).
  2. Look at the list. 3. Reload.
- **Expected:** a decided or empty task is not under "Needs you".
- **Actual:** "Needs you" sits over "Fix the greeting bug - No changes" and
  "Fix the null crash - Kept" while the top bar has no Needs you count; after a
  reload "Nothing needs you" sits over a "Ready for review" row (JUN-1).
- **Why it matters for Sofia:** she trusts the heading to tell her whether she
  is done; it says she is not, and she reopens tasks to look for a button.
- **Suggested fix:** while rows settle in place, drop the heading's word to
  match (no heading once nothing in it waits), instead of moving the rows.
- **Size:** small fix

### JUN-9 minor: toasts say "is done" for a task that only waits for review

- **Area:** ui/src/notify
- **Steps:** 1. One agent task. 2. Read the toast when it finishes.
- **Expected:** "Fix the null crash is ready for review: 1 file changed."
- **Actual:** "Fix the null crash is done: 1 file changed." with Review; an In
  my folder task with no changes also says "is done". Toasts stay until closed
  and stack over the list's bottom (`jun4-keep-line.png`).
- **Why it matters for Sofia:** "done" reads as "already in my project"; she
  thinks Keep happened by itself.
- **Suggested fix:** use the status word (Ready for review, No changes); let
  a toast go once its task is opened.
- **Size:** small fix

### JUN-10 minor: a branch `ovra/t1/agent` stays in her repository after Keep and Archive

- **Area:** crates/worktree, crates/core/src/orchestration
- **Steps:** 1. One agent task, Keep changes. 2. "..." > Archive.
  3. `git branch -a` in her folder (or the branch picker in VS Code).
- **Expected:** after Archive, no Ovra branch left; or a name and a place in
  Ovra that say what it is.
- **Actual:** `+ ovra/t1/agent` and a locked worktree in a temp folder remain
  after Keep and after Archive (within the session).
- **Why it matters for Sofia:** VS Code shows a branch she did not make; she
  fears her fix is on that branch, not on `main`, or that she should push it.
- **Suggested fix:** remove the copy's branch and worktree on Archive (and after
  the Undo window of a Keep); if it must stay, say so in Details.
- **Size:** small fix

### JUN-11 polish: words that need a lead to translate

- **Area:** ui/src/coordinator (`Box.svelte`), ui/src/side, ui/src/palette
- **Steps:** open How it runs; open the side on a ready task; Ctrl+K, type "undo".
- **Expected:** words from the glossary; Undo of a Keep findable.
- **Actual:** "One agent - Works alone in its own copy" (retired "own copy"; the
  page says "separate copy"); the side's "Task | Project" switch and "Mark as
  read" have no tooltip; the palette for "undo" offers "Undo file operation",
  "Unfold at cursor" and "Focus second editor group", nothing for the kept task
  (still open, concept-c #14).
- **Why it matters for Sofia:** each unknown word is a question to her lead.
- **Suggested fix:** "Works alone in a separate copy"; tooltips "Changes of this
  task / of your whole folder" and "Mark this file as looked at"; a palette entry
  "Undo Keep" while a Keep can be undone.
- **Size:** small fix

## What worked well

- Undo after Keep really restored her folder (`git status` back to before), and
  "Kept. Undo is beside "Kept" at the top." told her where it was.
- The request box showed the exact diff (`- teh` / `+ the`) and "in your folder
  demo-app" before she allowed it; Deny and explain asked "Why not? The agent
  reads it." in the moment it mattered.
- Keep waits until Show changes was pressed, so she could not keep unseen work.
- "In plain words" with one line per file is exactly what she needs for standup,
  once found; "What was done" and "Checked: No test or check command ran." sit
  right above the diff.
- The first screen ("your folder changes only when you keep a result") and the
  side's icon tabs all have tooltips; the side is 424 to 448 px wide, enough to
  read a small diff.
