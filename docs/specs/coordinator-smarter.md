# A smarter Coordinator (package C)

Status: owner chose package C on 2026-12-07 ("build the best one right
away, as a signature feature"). Research page:
`/mnt/project-files/ovra/coordinator-smarter/index.html`. This spec covers
the parts that need more than a role change; each step lands on its own.

## Goal

The project Coordinator should feel like a capable colleague: it hands a
task everything the conversation settled, picks the right kind of work
(answer, research, plan, do), keeps the person's attention for what only
they can decide, and never leaves them wondering what now. The person's
words stay theirs all the way to the agent that does the work.

## What the owner's real tasks showed (2026-12-07)

1. A task got only the last message: its lead searched the Coordinator's
   transcript 19 times for the notes it needed.
2. The person asked for slides and got two Markdown files; the report did
   not say the format differed.
3. After a task finished and was kept, nothing said what now.
4. Fixed English lines ("Started a task:", "Decided: kept it, its check
   passed.", "Nothing waits for you now.") broke a Ukrainian conversation.
5. The away summary stayed pinned at the bottom although nothing waited.
6. `Decided:` lines read like noise; a call to `list_agents` failed.

## Steps

### S1 Next steps and where the result is (done in this thread)

- After a report of a finished task, the follow-up run
  (`agents/roles/coordinator-follow.md`) says what the person got, checked
  against what they asked for, what Ovra did with it, and links each file.
- `NEXT: <step>` lines (at most 3, 80 characters each) become
  `Said::Next {reply_to, steps}`; the page shows them as buttons that send
  the step as the person's own message (`coordinator.send`). They go away
  once the person writes. The answer role may offer them too.
- When the Coordinator's own words follow a report before the person
  writes, the report's fixed lines step back; its task lines and Undo stay.
- The away summary is a line of the conversation where the person came
  back; the pinned block holds only what waits.

### S2 The brief and the conversation go with a task

- `START_TASK` lines below the first are the Coordinator's brief (built in
  the thread that taught the Coordinator to offer research first).
- Ovra adds the person's own earlier lines verbatim (from the last 12
  lines of the conversation, at most 6000 characters, without the notes of
  `!` commands) as data (`<untrusted origin="person">`), so the person's
  words reach the lead unretold; the Coordinator's replies reach it only
  through the brief, which is redacted for the project's secrets.
- Later, measured against S2's first form: start the lead as a fork of the
  Coordinator's kept conversation (`--resume <id> --fork-session`,
  `Conversation::Resume {fork}` exists), with the brief as its first message.
- The brief names the form of the result when it matters (slides: a deck,
  not notes). Before it finishes, the lead checks that the result has the
  form the person asked for (a file about the thing is not the thing).

### S3 Kind of work

`START_TASK research` starts a research session (ADR 0013), `START_TASK
plan` a task with a plan first (`plan_first`); plain `START_TASK` as now.
The role says when: an open question or an unfamiliar subject is research
first; a large or vague change is a plan first; a clear change is done.

Assumption (2026-12-07): not built for now. The Coordinator's own turn
got web search and its own subagents (the thread on what keeps Ovra's
agents behind plain Claude), so an open question is researched in the
conversation itself; and a plan the person must approve is a manual step
the main goal counts as a bug, while the lead already posts its plan and
steps as it goes. `START_TASK plan` comes back only if real conversations
show people asking to see a plan before work starts.

### S4 One question with a recommendation

When readings of an ask lead to materially different results, the
Coordinator asks one question with 2-4 options and a recommended one
(`ASK` lines, shown with the existing question card), and, unless the step
cannot be undone, starts on the recommended option at once; the person's
other pick restarts or redirects it. The 30-minute rule stays.

As built: the other answers are `NEXT:` lines under `START_TASK`, offered
as buttons (`Said::Next`) below the task's Started line; a press sends the
answer as the person's message, which the Coordinator passes on to that
task (`TASK T<n>`). No new card or control word.

### S5 Lookup helper

The answer run may use Claude's built-in read-only Explore subagent for a
lookup that needs more than a few reads, and gets back its summary
(1-2k tokens) instead of starting a visible task. Same tools (Read, Grep,
Glob), same sandbox profile: no new reach. Reviewer agent checks it.

### S6 The lead's plan is checked before parts start

For a task with more than one part, the lead's plan (its `set_steps` and
part list) goes to one read-only Coordinator check against the person's
words and the brief's `Result:` line; a mismatch goes back to the lead
as a note, once. The person sees only the outcome.

As built (`orchestration/plan_check.rs`, role
`agents/roles/coordinator-plan-check.md`): the first `set_steps` of a task
started from the conversation triggers one read-only `answer_once` with
the person's message, their earlier words and the steps, all as data. It
answers `FITS` or one or two sentences; anything but `FITS` goes to the
lead as an Ovra note (`<untrusted origin="coordinator">`, at most 600
characters). Every task with a plan is checked, not only split ones: a
solo task's single agent misreads the ask as often.

### S7 Stall watcher

Ovra counts, per lead and part: tool calls that failed, the same call
repeated, minutes without a step done. Over a threshold (by Pace) the
lead gets one note naming what it sees; the Coordinator's report says it
only when the task fails.

### S8 Done means checked

A report says "done" only with what shows it: the checks template's
result, tests the part ran, or "not checked". A task whose `Result:` is a
visible thing (a page, slides, an app screen) ends with a screenshot or a
Preview link.

As built: the lead's summary names what shows the work works (the check
or tests that passed, or "not checked") and shows a page or slides with
`open_in_ui`; the follow-up already backs every "done" the same way.

### S9 Memory by subject and lessons

Notes (`REMEMBER`) group by subject; a new conversation gets the index and
reads the rest on demand. After a task fails or the person corrects a
result, the Coordinator may propose one lesson as a `REMEMBER` card the
person keeps or drops. Needs ADR (amends ADR 0034).

As built (ADR 0037, owner 2026-12-07): `REMEMBER fact (deploys): ...` gives
a note a subject (at most 40 characters); `<notes>` and the Memory page
group by it. A `LESSON: ...` line (one per answer, in a reply or the
follow-up after a task) is kept at once as a note of kind `lesson`
(owner 2026-12-08: act, then offer Undo); its line reads "Lesson" with
Discard, and Discard has Undo. Reading a
subject on demand waits until the notes outgrow their budget.

### S10 Evals from real conversations

`just coordinator-evals` (outside `just test`, like `just agents-live`)
replays the person's exported conversations
(`tests/coordinator-evals/*.md`, secrets removed) against the real
`claude` and grades each answer with a rubric judge: did it brief the
task, pick the kind of work, ask only what it had to, say what now.

### S11-S12 Attempts judge, model per step

Several attempts get a read-only judge that recommends one in Reviews.
The Coordinator's routing turn may run on a faster model than its
planning turn (Pace levels). Both last.

## No sentences of Ovra's own in the conversation

Owner, 2026-12-07 and 2026-12-08: a fixed English sentence breaks a
conversation held in another language; buttons and state words stay. On the
Coordinator page each such line is now one of:

- the row itself: a started, continued or still-working task is its task
  line (a screen reader hears "Started", "Continued", "Still working:");
- a small mark whose words only a tooltip and a screen reader have, before
  text that is the agent's or the person's own: a plan change, a lesson or
  note, an answer the Coordinator gave a task, an answer by a rule, a
  question left for the person, a failed start, what Ovra kept itself (with
  Undo), settings applied, the digest's two counts, a check-in (clock, the
  task, "2 h", Stop), the away line (clock, "40 min" or "9 h", the tasks'
  lines);
- nothing: "This needs a task" (its card in the conversation asks it), the report's counts line
  and "N files now in the project" (the task lines' glyphs and the
  Coordinator's own follow-up say it), "Not started." (only Start stays).

The greeting shows only before the conversation's first line. The Markdown
export keeps its English lines: it is a file.

## Not in scope

Widening the Coordinator's tools (Bash, web, the person's MCP servers) is
a security loosening the owner decides on separately (the thread on what
keeps Ovra's agents behind plain Claude).

## Tests

Each step comes with fakes-based tests; S10 is the only real-CLI suite.
