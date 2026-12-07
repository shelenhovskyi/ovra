# The Coordinator as a partner

Status: approved by the owner on 2026-12-04 ("Sounds good" to the
feasibility review of the eight items). ADR 0028. Builds on
`coordinator-answers.md`, `coordinator-lead.md`, ADR 0025 and ADR 0027.

## Goal

The person talks to the project's Coordinator as to a colleague in a chat
app: it remembers the project, answers, advises, sets tasks, leads them,
goes on with stopped ones and reports, in plain words. The detail grows one
level at a time: the Coordinator in plain words, the task's lead concrete
(plan, parts and files, decisions), the parts in full (tools, commands,
diffs), as today.

## 1. One conversation with the project's memory

Today each message is a fresh `answer_once` run with the facts and the last
12 lines. Now:

- Ovra keeps the Coordinator's `claude` session id per project and resumes
  it for each message (`--resume`, same agent and account as the project's
  default). The prompt of a resumed turn carries the facts as of now, the
  conversation's lines since its last answer and the message; the role
  text goes only into the first turn of a session.
- Access does not change: read-only sandbox, `Read`, `Grep`, `Glob`, no MCP,
  no commands. A label (`START_TASK`, `TASK`, `RESUME`, `ANSWER`, `SAY`) is
  still its only way to act, parsed as today.
- The journal: Ovra's own lines of the conversation (the person's
  messages, tasks started, reports with how each task ended, answers given
  for the person, choices made alone), never the Coordinator's replies, from
  before the last 12 lines and since the person last started over; each
  line cut to 200 characters, at most the latest 200. Every new session
  gets it in `<journal>` marks, as data.
- A new session starts when the last turn's context passed 60% of the
  model's window, or after 8 hours without a message. Before it does, the
  old session is asked once, without tools, for a handoff of at most 15
  lines (open threads, what the person prefers); the new session gets it in
  `<handoff>` marks after the journal. The person sees no break.
- When resuming fails (the session is gone, another account), Ovra starts a
  new session with the journal at once.
- "Start over" (`coordinator.start_over`) ends the session and clears the
  journal: the person asked to forget.

## 2. Plain words

The Coordinator's prompts (`coordinator-answer.md`, `coordinator-follow.md`)
ask for a colleague's chat message: no code, file paths, branch names,
commands, part names or labels unless the person asks about the code
itself; tasks by their titles; every "done" backed by what shows it. Ovra's
own lines in the conversation (Started, Report, Passed on) already use
titles and words.

## 3. How much it decides: Checks with you, Balanced, On its own

A segmented control "Decides" in the Coordinator page's header, per
project, saved with the project's settings (`coordinator.decides`, values
`asks`, `balanced`, `alone`; default `balanced`). Its tooltip says it does
not change access.

|                                                           | Checks with you              | Balanced                                  | On its own                                                  |
| --------------------------------------------------------- | ---------------------------- | ----------------------------------------- | ----------------------------------------------------------- |
| Start a task                                              | asks first (Start / Not now) | starts                                    | starts                                                      |
| A part's question the task, rules or earlier words settle | the lead asks the person     | the lead answers, says so                 | the lead answers, says so                                   |
| A question only the person can answer                     | asks                         | asks                                      | takes its recommendation after 30 min when it can be undone |
| Finished work                                             | the person keeps it          | as Settings > Agents says (`review_each`) | kept when its check passed, else the person                 |
| Failed task the person asked for                          | tells the person             | tells the person                          | resumes once (`RESUME`, never Full access or Bypass)        |

At every position the person decides a change of the goal, a step that
cannot be undone, any loosening of security, and every approval.

## 4. Choices it made alone: one line with Change

`Said::Decided` grows from "settled by a rule" to every choice made alone:
a question answered, a task started without asking, work kept, a failed
task resumed. The line says what and why in one sentence; Change puts a
quote of it in the reply box ("About: …") so the person says what they want
instead, and the Coordinator routes that as any message. A choice that can
no longer be undone says so in its line instead of offering a revert.

The task's lead says a choice it made in plain words where it matters,
with no `Decided:` label (owner, 2026-12-07: the label read as noise).

## 5. Progress: the task's steps as a checklist

- The lead writes its plan as 3 to 6 steps worded for the task ("Check the
  Apple sign-in on the server", "Test the whole sign-in"). A new IDE tool
  `set_steps {steps: [String], current: u32}` (lead only; it reaches
  nothing, so it is not a loosening) stores them on the task; it updates
  them as the plan changes. A step whose part ended is done even when the
  lead forgets.
- `agents.session` carries `steps: [{text, state: done|now|next|waits}]`.
- Shown: the task's card in the Coordinator conversation lists the steps
  with a state glyph (spinning = now, dashed = next, check = done, warm =
  waits for the person); the task's row shows its glyph and the steps done
  of all ("1/4"; "4/4" only once the plan is over, and a kept or discarded
  task counts every step done); the
  task's header says "Step 2 of 4" and the checklist leads its
  conversation. Elapsed time ("9 min so far"), never time left, never a
  percent.
- A task without steps (a one-agent task, an older one) shows as today.

## 6 to 8. Lead, parts, breadcrumbs

- The lead's prompt: its messages are read first by the Coordinator; it
  posts the plan (parts and their files), its choices in plain words and short notes.
- The side's Terminal tab follows the part picked on Parts or Changes, with
  chips to switch (pressing the shown part shows the whole task's).
- The task's header leads with "Coordinator ›" (to the person's line that
  started it) and, on a part's page, the task it belongs to. They replace
  "Your message" and "Open …" in More.

## Build order

1. Prompts (2, 6), breadcrumbs (8), Terminal by part (7). Done.
2. Decides setting and its three behaviours (3), with Decided lines (4).
3. One session per project with the journal and handoff (1): the runtime
   returns the session id of `answer_once` and takes one to resume.
4. Steps (5): the IDE tool (security review of `tools.json`), protocol,
   UI.

Each step lands on its own with tests (fake agents), within the test
budgets.
