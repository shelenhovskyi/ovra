# Kateryna, the data scientist: people round

Build: `main` b2c6fab (prebuilt `ui/dist` and `target/debug`), headless,
Playwright Chromium 158, 1440x900, light. Scripted fake agent, plus the real
Claude driver against `fake-claude` playing `interrupted.jsonl` (a 2.5 minute
`ping`) and a copy of `edit_allowed.jsonl` whose `echo` returns an
83-line Python traceback (`KeyError: 'price_usd'` on the last line).
Scope: first screen, giving a task (In my folder, Coordinator), requests,
following a long command, reading command output, opening output files
(CSV, JSON, PNG) from the task and from the project, review of a part's
changes in its copy, Keep, Undo, `!` commands, the side (Changes, Files,
Terminal, Activity; Side and Full), the palette, reload after a break.
Fixtures: `small`, plus her own `analysis/clean.py`, `out/clean.csv`,
`out/summary.json` and `out/hist.png`. For the part review, `out/plot.png` and
`out/result.csv` were written into each part's copy from the script, as if the
agent had made them. Eight script runs; screenshots in
`/mnt/project-files/ovra/ux-people/data-scientist/`.

## Summary

Kateryna could give a task, answer its requests, see that it was working,
open her CSV, JSON and PNG from the project's Files or the palette, and Keep
and Undo. She lost the most time on the two things she cares about most:
what a command printed and what files it made. The conversation cuts a
traceback before its last line, which is the error. In a separate copy her
plot shows as "Binary files differ", and her outputs are folded away as
"Generated files". A long command shows nothing while it runs, the screen
shows two clocks that disagree, and when she stops it the command reads
"Not run". The app feels calm and readable, but it is built for code diffs
more than for results.

## Findings

### DS-1 major: Command output keeps its first 2000 characters, so a traceback loses the error line

- **Area:** ui/src/agents (`Transcript.svelte`, `clip`), ui/src/side (`AgentCommands.svelte`, `firstLine`)
- **Steps:** 1. Task in my folder; the agent runs a script that fails with
  an 83-line Python traceback (5257 characters). 2. Open the step
  "Run … failed" in the conversation. 3. Open the side's Terminal tab.
- **Expected:** The end of the output, where Python prints
  `KeyError: 'price_usd'`, is what I see first, or at least what I can see
  without leaving the conversation. A collapsed row says the error.
- **Actual:** The step shows "Output, 83 lines:" and then the first 2000
  characters, ending in the middle of a `File "…/frame.py"` line and
  "… 3257 more characters". The exception line is never shown in the
  conversation (`ds-1-traceback-cut.png`). The side's Terminal row shows
  "Failed: Traceback (most recent call last):", the one line that is in
  every traceback (`ds-1-terminal-first-line.png`). The full output is there
  only after a click on that row in the side.
- **Why it matters for Kateryna:** She reads errors from the bottom up, like
  every Python user. With this cut, a failed run looks the same as every
  other failed run, so she has to open the side panel each time.
- **Suggested fix:** Keep the tail rather than the head. Show the last
  ~2000 characters, or the last 30 lines, after "… N earlier lines", the way
  `CommandRuns.svelte` already does for her own `!` commands. In the side's
  collapsed row, a failed command shows its last non-empty line, not its first.
- **Size:** small fix

### DS-2 major: In a separate copy, a plot or data file the agent made cannot be seen before Keep

- **Area:** ui/src/review (diff of a file), ui/src/code (`TaskCode.svelte`), ui/src/viewers; core reading a file from a task's copy
- **Steps:** 1. Coordinator task "Clean the sales script: a function, a
  test, and the plot"; it splits into parts that work in copies. 2. The
  part makes `out/plot.png` and `out/result.csv` in its copy. 3. Open the
  part, then Show changes, then expand "Generated files". 4. Side, then
  Files, then plot.png.
- **Expected:** The plot is drawn (before and after for a changed image,
  just the image for a new one), and the CSV can be read as a file before I
  decide to keep it.
- **Actual:** Both places show raw git text: `diff --git a/out/plot.png
  b/out/plot.png … Binary files /dev/null and b/out/plot.png differ`
  (`ds-2-plot-binary-in-review.png`). The CSV shows only as `+` lines.
  "Open the whole project" opens my folder, which does not have the file
  yet. The only way to see the plot is to Keep first, then open it from
  Project Files, and then Undo if it is wrong.
- **Why it matters for Kateryna:** "Check the output files, keep it" is her
  whole session. Keeping in order to look turns Keep into a gamble, and a
  plot is the one output she cannot judge from a diff. The copy's Files
  (O2) are planned for later, but without them the default Coordinator flow
  does not work for her today.
- **Suggested fix:** Two options. (a) Small: the review and Task Files draw
  a changed image from the copy (the core reads the file at the copy's path
  for that session, read-only) and open a changed text file in the normal
  read-only viewer from the copy, not only as a patch. (b) Larger: move O2
  forward, so Task Files lists the copy's tree and opens any file in it with
  the same viewers as Project Files.
- **Size:** flow change

### DS-3 major: Her outputs in `out/` are folded at the end of the review as "Generated files"

- **Area:** ui/src/review (`model.ts`, `GENERATED`)
- **Steps:** 1. As in DS-2: a part writes `NOTES.md`, `out/plot.png` and
  `out/result.csv`. 2. Show changes.
- **Expected:** The CSV and the plot, which are the results she asked for,
  are listed with the other changes, or first.
- **Actual:** The review lists NOTES.md, then one folded row
  "Generated files 2". Any path under `out/`, `build/`, `target/`, `dist/` or
  `coverage/` counts as program-written and is folded under that row
  (`ds-2-plot-binary-in-review.png` shows it unfolded). "Changes 3" in the
  header counts them, but at first sight the review shows one file.
- **Why it matters for Kateryna:** In data work `out/`, `results/` and
  `figures/` hold the deliverable, not build noise. She may Keep without
  ever opening the files she cares about.
- **Suggested fix:** Do not fold new data and image files (`.csv`, `.tsv`,
  `.json`, `.parquet`, `.png`, `.svg`, `.jpg`, `.html`) even when they are
  under `out/`. Keep folding minified bundles, snapshots, maps and
  generated code.
- **Size:** small fix

### DS-4 major: A long command shows no progress, and the screen shows two clocks that disagree

- **Area:** ui/src/task (`LiveLine.svelte`, header in `header.ts`), ui/src/centre
- **Steps:** 1. Task in my folder: "Run `ping -c 120 127.0.0.1` …". 2. Allow
  the command. 3. Watch it for 2.5 minutes.
- **Expected:** One clear "Running for 1m 05s" and, if Ovra cannot show
  output while the command runs, a word saying when it will show.
- **Actual:** The header says "Working · under 1 min" while the line above
  the reply box says "Running: ping -c 120 127.0.0.1 · 1m 05s"
  (`ds-4-two-clocks.png`). At 2m 40s the header says "Working · 2 min". The
  header counts from when the request was answered; the live line counts
  from when the command was asked for, including the time it waited for
  her. Neither says which. The step "Run ping -c 120 127.0.0.1" in the
  conversation has no running mark, and nothing printed appears until the
  command ends. That is a limit of `claude -p`, which sends Bash output only
  at the end, but the screen does not say so.
- **Why it matters for Kateryna:** She runs things that take minutes
  (loading data, fitting a model). Her persona file asks for exactly this:
  "still working, and for how long". Two different numbers make her doubt
  both, and with no output she cannot tell a slow run from a stuck one.
- **Suggested fix:** One clock while a command runs: the live line's
  duration, counted from when it started running (after Allow). The header
  then drops its own duration, or shows the same number. After about 30
  seconds, the live line adds "output shows when it ends" once, at the
  moment it matters.
- **Size:** small fix

### DS-5 major: A command she stopped after 2 minutes 40 seconds reads "Not run"

- **Area:** ui/src/agents (`Transcript.svelte`, how an interrupted tool result is drawn)
- **Steps:** 1. As in DS-4, let the command run for 2m 40s. 2. Press Stop.
- **Expected:** "Stopped after 2m 40s", and its output so far if there is any.
- **Actual:** The step reads "Run ping -c 120 127.0.0.1 Not run", followed by
  "You interrupted this turn." (`ds-5-stopped-not-run.png`). The CLI's
  result text says that the call was stopped while running, not refused.
- **Why it matters for Kateryna:** "Not run" tells her that her output
  folder is untouched. A script that ran for minutes may have half-written
  `out/clean.csv`, and she may then trust a file that is wrong.
- **Suggested fix:** An interrupted tool result reads "Stopped" with how
  long it ran. Keep "Not run" for calls that were denied or never started.
- **Size:** small fix

### DS-6 minor: File names in the conversation do not open the file

- **Area:** ui/src/agents (`Transcript.svelte` steps, `links.ts`), ui/src/side
- **Steps:** 1. Folder task "Checkpoint: write the cleaned table"; the agent
  writes `one.txt`. 2. In the conversation, click "Wrote one.txt" (the step)
  and the file name in "Claude: Wrote one.txt.".
- **Expected:** The file opens in the side's viewer: an image as an image, a
  CSV in the file view.
- **Actual:** The step opens to "File: one.txt / Content: … / Output, 1 line:
  done". There is no link or button to the file (no controls in the open
  step), and a file name in Claude's text is a link only if Claude wrote it
  as a markdown link, and only in a folder task. Getting to the file took
  five clicks (Changes, Files, Your project, the `out` folder, the file).
  Ctrl+K with the file name and Enter also works, in three steps.
- **Why it matters for Kateryna:** She thinks "what did it produce?" and
  expects to click the name of the thing it produced.
- **Suggested fix:** In a Write or Edit step, the path is a button that
  opens the file in the side: Project Files for a folder task, Task Files
  (DS-2) for a copy. Also drop the "Output, 1 line: done" that a successful
  write adds.
- **Size:** small fix

### DS-7 minor: In a folder task, the red button for changes already on her disk says "Discard"

- **Area:** ui/src/review (the decision bar in the task's dock)
- **Steps:** 1. Folder task writes `one.txt` and is Ready for review.
  2. Show changes.
- **Expected:** The glossary's word for this case: "Undo these changes".
- **Actual:** A red "Discard" next to "These changes are already in your
  folder; Keep accepts them." (`02-wrote`, `06-open-one` in the scratch runs).
- **Why it matters for Kateryna:** "Discard" next to her output files sounds
  like "delete my files". "Undo these changes" says that her folder goes back
  to how it was before the task.
- **Suggested fix:** Use "Undo these changes…" for direct-mode items, as
  `docs/glossary.md` says. Add "Discard" to the words test for the folder
  task's dock.
- **Size:** small fix

### DS-8 minor: A finished task with nothing to decide sits under "Needs you"

- **Area:** ui/src/list
- **Steps:** 1. Folder task ends with "No changes" (or after Keep, "Kept").
  2. Look at the list while still in the task.
- **Expected:** "Needs you" holds only what needs her. The top bar's count
  and the section heading agree.
- **Actual:** The top bar's "Needs you" count is gone, but the card,
  "No changes" or "Kept", stays under the "Needs you" heading
  (`07-turn-done`, `07-kept`). A traceback task that ended "No changes"
  sits there too, and nothing on its card says that a command failed.
- **Why it matters for Kateryna:** She cannot tell whether she still has
  to do something, and a run that failed looks the same as one that worked.
- **Suggested fix:** If the card settles in place on purpose (concept-c #3),
  remove the "Needs you" heading above it once nothing in the group waits
  for her. A task whose last command failed says "Last command failed" in
  its card's second line.
- **Size:** small fix

### DS-9 polish: CSV opens as plain text and JSON as one long line that runs off the side

- **Area:** ui/src/viewers
- **Steps:** 1. Project Files, then `out/clean.csv` (203 rows), then Full.
  2. `out/summary.json` (one line).
- **Expected:** Columns she can scan; JSON indented.
- **Actual:** The CSV is shown as plain text with line numbers and the
  status bar says "Plain text" (`ds-csv-plain-text.png`). The JSON is one
  line, cut at the side's edge, with no wrap. Images work well ("hist.png,
  1 × 1 pixels, shown 64× larger").
- **Why it matters for Kateryna:** Checking that a cleaned table "looks
  right" is her main check. A table view is planned as an extension viewer
  (redesign-board, extension level 4), so it is not a finding on its own
  here. JSON is the cheap part.
- **Suggested fix:** Pretty-print JSON in the read-only view (the "Edit"
  button keeps the raw text). Leave the CSV table to the planned viewer.
- **Size:** small fix

## What worked well

- She could tell the states apart: "Wants approval · waiting under 1 min",
  "Working" with a spinner, "Running: <command> · 1m 05s", "Ready for
  review", "Kept", "Stopped". The folder task says "In your folder" in its
  header.
- The request box shows the exact command, and "The agent says: List files"
  in plain words.
- `!python3 analysis/clean.py` in the reply box ran as a "You ran" block
  with its state, its time and "Goes to Claude with your next message".
  This is the quickest way for her to check a result herself.
- Project Files and the palette (Ctrl+K, `result.csv`, Enter) open her
  files, and images render with their size.
- The side's Terminal tab shows the full output of every command once
  opened (all 5257 characters of the traceback).
- Keep shows Undo next to "Kept". After a reload the Coordinator page says
  what is waiting ("These wait for you: Ready for review …").
