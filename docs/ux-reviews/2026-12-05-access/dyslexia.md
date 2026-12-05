# Olena (dyslexia, working-memory trouble): access round "people with different needs"

Build: e988bd8, headless, Chromium 158.0.8127.88, 1440x900 (also 125% CSS zoom
and WCAG 1.4.12 text spacing through `page.addStyleTag`).
Scope: telling the Coordinator a task, following it, answering questions and
settings cards, review, Keep and Undo, errors, coming back after a reload.
Fixtures: `small`. Fake agent for 5 walks ("Plan and ...", plain task,
"Questions about TestFlight", "Broken ...", "Harsh layout check"); real
`claude` CLI for 2 runs ("What does this project do?", "Add a short usage
section to README.md"). Both real runs started and finished in under 30 s.
Screenshots: `/mnt/project-files/ovra/ux-access-2026-12-05/dyslexia/`.

## Summary

Olena can do the job: the Coordinator's real answers are plain and well
structured, Keep says what it does before she presses, and text spacing
leaves the transcript, buttons and cards readable. What costs her most is
when the screen says something she then has to act on from memory: the real
Coordinator tells her "you can undo that" but Undo is hidden in a "..." menu,
a failure shows Ovra's own note to the agent with markup and an HTTP code,
and the question she is answering is cut off under text spacing. Around
that, lines run to 90 to 108 characters, one helper has three names on one
screen, and activity lines speak in tool names and bare "1 failed" counts.

Measured (whole flow, every screen walked): no italics, no justified text,
no all-caps, line-height at least 1.33 everywhere (body 15/22 px). Smallest
text is 12 px (list state words, "Needs you" heading, the consequence line
under each answer option). Longest prose line: 108 characters (task
transcript), 89 to 101 on the Coordinator page.

## Findings

### DYS-1 major: After Ovra keeps a change by itself, the Coordinator says "you can undo that", but there is no Undo on the screen

- **Area:** ui/src/centre (TaskCentre.svelte, line 178: "Access, Undo and Commit... wait in More"), ui/src/coordinator (the started-task rows)
- **Steps:** 1. Real claude, Balanced. Tell the Coordinator "Add a short usage
  section to README.md". 2. About 25 s later the row says Kept. Open the task.
  3. Read the last message. 4. Look for Undo. 5. Go back to the Coordinator page.
- **Expected:** "Undo" right next to "Kept automatically" in the task header,
  and on the Coordinator page row that says the task was kept, so the
  sentence "you can undo that" points at something she can see.
- **Actual:** The header says "Kept automatically" and "Bypass". The message
  says "README.md now has a short Usage section. Your settings kept it in the
  project automatically, and you can undo that." Undo is the first item of
  the unlabelled "..." menu ("Undo Keep, Commit..., Access: Bypass..., Details,
  What it did without asking, Rename..., Upload and open a pull request...,
  Find in conversation, Copy as Markdown, Save as Markdown..., Archive").
  The Coordinator page shows the task twice with a check mark and
  "1 file now in the project.", and no Undo button (counted: 0)
  (`dys1-kept-undo-hidden.png`, real run 2 log "task more menu").
- **Why it matters for Olena:** she needs to know she can take a step back
  before she trusts an automatic Keep. "You can undo that" makes her hunt
  through 11 menu items while holding the goal in mind. The `UndoDecision`
  button already exists and is shown on waiting rows only.
- **Suggested fix:** show `review/UndoDecision.svelte` beside the state word in
  the task header while `review.undoable` is not empty (as WaitRow does), and
  on the Coordinator row of a kept task. Keep "Undo Keep" in More as well.
- **WCAG:** 3.3.4 Error Prevention (reversible), in spirit.
- **Size:** small fix.

### DYS-2 major: A failed task shows Ovra's note to the agent, with markup and "API Error: 529 Overloaded", instead of saying what happened and what to do

- **Area:** ui/src/agents (Transcript, how `MessageFrom::Ovra` notes are shown), crates/core/src/orchestration/lead.rs (`resume`, line ~418)
- **Steps:** 1. Tell the Coordinator "Broken build fix" (fake: the service is
  busy, also on Ovra's retry). 2. Open the task.
- **Expected:** One plain line with the point first, for example: "The
  service was busy. Ovra tried again and it failed again. Press Resume to try
  once more." The status says it failed (glossary: "Tries again soon" while
  Ovra retries).
- **Actual:** Status "Stopped" (she stopped nothing). Under her message, in
  grey: "Your last turn failed. Go on with the task from where it stopped. The
  error, as the runtime reported it: <untrusted origin="failure">API Error:
  529 Overloaded</untrusted>". The toast says "Task: Broken build fix failed:
  API Error: 529 Overloaded" (`dys2-failure-note.png`). The same pipe puts
  Ovra's other notes to the lead on screen: "New on your task's board" five
  times in one folded line on the "Plan and ..." task (`dys4-list-titles-cut.png`).
- **Why it matters for Olena:** she reads the first words only. "Your last
  turn failed. Go on with the task" reads as an order to her, and the rest is
  tags and a number. She cannot tell whether she did something wrong or what
  to press.
- **Suggested fix:** do not render notes written for the agent as transcript
  text. Show a failure as one Ovra line built by the UI from the failure kind
  (busy service, usage limit, crash), with the next step in it, and the raw
  error behind "Details". Same for "New on your task's board" (still open:
  ADHD-9 from 2026-12-04).
- **WCAG:** 3.3.1 Error Identification, 3.3.3 Error Suggestion.
- **Size:** small fix for hiding the note and the wording; flow change for the
  status (show "Tries again soon" during Ovra's retry, "Failed" after).

### DYS-3 major: Under text spacing the question she is answering is cut with "...", and the cut part is the choice itself

- **Area:** ui/src/coordinator/Questions.svelte (`.q`, line 294: `white-space: nowrap; text-overflow: ellipsis`), same rule in Decided.svelte line 91
- **Steps:** 1. Tell the Coordinator "Questions about TestFlight" (also seen
  with "Plan and add Sign in with Apple"). 2. Apply WCAG 1.4.12 text spacing
  (line-height 1.5, letter 0.12em, word 0.16em, paragraph 2em). 3. Open the
  first question.
- **Expected:** The whole question wraps onto two lines; the preselected
  answer moves below it.
- **Actual:** "#08 Tab bar icons look blurry on iPhone SE. Redraw ..." and
  "Should Apple sign-in show in the phone app too, or..." The lost words are
  "or switch?" and "only on the website?", the two choices. The open row does
  not repeat the question, so there is no place to read it whole; the
  preselected answer ("Switch to SF Symbols", "Website and phone app") keeps
  its full width (`dys3-question-cut-spacing.png`; metrics: `X <span q>`
  clipped only with spacing). Everything else on the Coordinator page, the
  task page and the review survived text spacing without clipping.
- **Why it matters for Olena:** she uses browser text spacing every day. A
  question with its alternatives cut off is one she cannot answer without
  guessing, at the exact moment she is asked to decide.
- **Suggested fix:** let `.q` wrap (`white-space: normal`), and put the
  chosen answer on its own line under the question (or give the question
  priority with `flex-shrink: 0` on nothing but the question).
- **WCAG:** 1.4.12 Text Spacing.
- **Size:** small fix.

### DYS-4 minor: In the task list a task's name shrinks to two words once its state appears, and Ovra renames her task while she watches

- **Area:** ui/src/list (row title, ProjectBlock.svelte ~line 353), crates/core/src/agents/naming (task names)
- **Steps:** 1. At 1440 px, start "Plan and add Sign in with Apple". 2. Open it;
  wait until it is Ready for review. 3. Real claude: start "Add a short usage
  section to README.md" and watch the list.
- **Expected:** Her task's name stays readable in full (wrap to two lines),
  and it stays in her words.
- **Actual:** "Plan and add Si..." with "Asks you 3/4", then "Plan and ..."
  with "Ready for revi..." (both cut; `dys4-list-titles-cut.png`), at 100%
  with a wide window. "Fix the typo in ..." the same. With text spacing:
  "Plan and ...". The real run showed "Add a short usage section to
  README.md" for 20 s, then "Add README usage section"; the list, the header
  and the Coordinator page then use the new name while her own bubble keeps
  the old words.
- **Why it matters for Olena:** she finds a task by its first words. Two
  tasks that both start "Plan and" are the same row to her, and a name that
  changes means she has to remember both.
- **Suggested fix:** wrap the title to two lines and put the state word on a
  line of its own; keep the person's words as the title when they are short
  (for example under 60 characters) instead of renaming.
- **Size:** small fix (wrap); flow change (when to rename).

### DYS-5 minor: Answer text runs to 89 to 108 characters per line

- **Area:** ui/src/shell/theme.css (`--read-w: 768px`, line 147), markdown prose in ui/src/agents
- **Steps:** 1. Real claude: ask "What does this project do?". 2. Fake: open
  "Harsh layout check". 3. Measure characters per rendered line.
- **Expected:** Prose at about 60 to 75 characters per line; code and tables
  may stay wide.
- **Actual:** 89 characters per line in the real Coordinator answer, 101 in
  the Coordinator's greeting line, 108 in a task message (all at 768 px, 15 px
  text). At 125% zoom the column grows to 960 px and the lines stay as long
  (`dys5-long-lines-reply-overlap.png`).
- **Why it matters for Olena:** past about 80 characters she loses her place
  when her eyes jump back to the start of the next line, and rereads.
- **Suggested fix:** cap prose, not the column: `max-width: 70ch` on
  paragraphs and list items inside the reading column; code blocks and tables
  keep `--read-w-wide`.
- **WCAG:** 1.4.8 Visual Presentation (AAA, width no more than 80 characters).
- **Size:** small fix.

### DYS-6 minor: One helper has three names on one screen, and the message box has two

- **Area:** crates/core/src/orchestration (lead and Coordinator prompts), ui/src/task/Composer.svelte (line 67)
- **Steps:** 1. Real claude, "Add a short usage section to README.md".
  2. Open the task and read top to bottom.
- **Expected:** One word for one thing (glossary: "part"; "Claude", never
  "worker").
- **Actual:** The real lead writes "I've started a helper called
  readme-usage", then "the readme-usage worker's copy. The worker is still
  checking it"; Ovra's own lines say "started part readme-usage", "Part
  readme-usage asked for review", "stopped a part". The box below says
  "Message the agent", its label is "Message to Claude", the messages are
  headed "Claude", and the page is reached through "Coordinator". The fake
  also writes "workers", but the real run shows the same mix.
- **Why it matters for Olena:** three words make her think there are three
  things: a helper, a worker and a part.
- **Suggested fix:** tell the lead and Coordinator in their prompts to call a
  part "a part" and to avoid "worker" and "helper" (the glossary table can be
  quoted); change the placeholder to "Message Claude".
- **Size:** small fix.

### DYS-7 minor: Activity lines speak in tool names and bare failure counts

- **Area:** ui/src/agents/Transcript.svelte (folded summaries; `title={file ?? step.use?.name}` at line 416)
- **Steps:** 1. Real claude task, read the folded lines. 2. Hover the
  "Started part ..." and "Asked a question" lines on the "Plan and ..." task.
- **Expected:** Plain verbs ("Started a part"), and a failure that says what
  failed and whether it matters.
- **Actual:** "Read 5 files, searched 2 times, use spawn_agent, started part
  readme-usage, 1 failed"; opened, the failed step is "Use spawn_agent /
  failed" with no reason, and the task still worked. Fake: "Edited 1 file,
  ran 1 command, mark changes ready, 3 failed" on a task marked "No changes".
  Tooltips read "mcp__ovra__spawn_agent" and "mcp__ovra__ask". Ovra's line
  "Part apple-button ended its turn without asking for review" uses "turn".
- **Why it matters for Olena:** "failed" in the first words alarms her, and
  "spawn_agent" is a word she cannot read past.
- **Suggested fix:** map Ovra's own MCP tool names to plain verbs (as for
  Read and Edit); say "1 step failed; it went on" or leave a retried failure
  out of the summary; use the plain name in tooltips; "stopped without asking
  for review" instead of "ended its turn".
- **Size:** small fix.

### DYS-8 minor: The review says "Checked: ..." and "No checks ran." one line apart

- **Area:** ui/src/review/Summary.svelte (line 90)
- **Steps:** 1. Real claude run 2, open the side panel's Changes for the kept task.
- **Expected:** One statement about checking, in plain words.
- **Actual:** "Added a "## Usage" section to README.md ... Checked: re-read the
  file; diff is 8 insertions and 0 deletions in README.md only, and the code
  fence is closed." then "No checks ran." In run 1 the Coordinator listed
  "cargo build succeeds" for the same kind of change. "Mark as read" sits
  beside the file name with nothing saying what it does.
- **Why it matters for Olena:** two lines that disagree make her stop and
  reread both, and she cannot tell which one to believe.
- **Suggested fix:** say what the line means: "No project checks are set
  up" (with a link to set them), or leave it out when the part reports its
  own check; rename "Mark as read" to "Seen" with a tooltip.
- **Size:** small fix.

### DYS-9 minor: The words that decide an answer are the smallest on screen

- **Area:** ui/src/coordinator/Questions.svelte, ui/src/list
- **Steps:** 1. "Questions about TestFlight"; open the first question.
- **Expected:** Each option's consequence at the body size (14 to 15 px) and
  the Coordinator's reason labelled as such.
- **Actual:** The consequences ("Keeps the look; needs the designer's
  files", "Ships 2.4 with the blur") are 12 px grey. The Coordinator's reason
  sits under the answer field as an unlabelled 12 px line: "Same look as the
  system, no files to wait for. Meanwhile: fixing #10 to #14, spacing"
  (`dys3-question-cut-spacing.png`). State words in the list are 12 px too.
- **Why it matters for Olena:** she reads the big words and skips the small
  grey ones, and those are the ones that say what each choice costs.
- **Suggested fix:** consequences in `--t-small` (14 px) at body colour; start
  the reason with "Why:" and keep "Meanwhile" for a second sentence.
- **Size:** small fix.

### DYS-10 polish: The "Reply" pill covers words of an answer on hover

- **Area:** ui/src/coordinator (message actions)
- **Steps:** 1. Real claude, ask "What does this project do?". 2. Leave the
  pointer over the answer.
- **Expected:** The action sits beside the text, not on it.
- **Actual:** "Reply" sits over the end of the first line: "it looks like
  samp[Reply]le" (`dys5-long-lines-reply-overlap.png`).
- **Why it matters for Olena:** a covered word is one she has to guess, and
  the pointer usually rests where she reads.
- **Suggested fix:** reserve a gutter for the pill to the right of the
  column, or show it below the message.
- **Size:** small fix.

### Still open (one line each)

- Still open: ADHD-9 (2026-12-04), the task conversation is a stream of internal events ("New on your task's board" x5).
- Still open: ADHD-6 (2026-12-04), state word only on hover or select; also on Coordinator page rows, where "Kept" and "No changes" are the same check glyph with the word hidden.
- Still open: ADHD-4 (2026-12-04), "Test the whole sign-in" keeps spinning on a task that is Ready for review.
- Still open: SR-6 / ADHD-8, Keep appears only after every part chip was opened; "Show changes · 3" does not change after the first.
- Still open: SEC-2 (2026-12-04), the red "Bypass" word on every task, explained only in a tooltip.
- Still open: LV-7, after a reload she lands on the Coordinator page, not on her task.
- Note: Chrome's own "font size" setting has no effect (all sizes are px; at
  24 px default the body stays 15 px). Browser zoom works, and the desktop
  app has Window size, so this is not a WCAG failure.

## What worked well

- The real Coordinator answers plainly: a one-sentence point first, bold
  lead-ins, short bullets, no jargon she had to look up.
- Keep says what will happen before she presses: "Keep adds these changes to
  your project. Nothing is uploaded." After Keep: "Kept all 3 parts."
- Text spacing: apart from DYS-3, nothing clipped or overlapped on the
  Coordinator page, the task page, the review or the settings card; buttons
  and pills grew with the text.
- No italics, justified text or all caps anywhere; line height is generous.
- The Coordinator page sums up a kept task as "1 file now in the project."
- "3/4" has the tooltip "3 of 4 steps done".
