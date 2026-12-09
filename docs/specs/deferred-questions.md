# Questions that wait

Status: approved by the owner (2026-12-02): variant "B · Calm" of the
prototypes, with the one-by-one walk as its keyboard mode and the 30-minute
rule as a switch that is off by default. Prototype (not in the repo):
`/mnt/project-files/ovra/redesign-2026-12/deferred-questions/`.

## Problem

When the person steps away, an agent that reaches a choice either stops and
waits, or guesses. The person wants it to write the question down and keep
working on everything that does not depend on the answer, and to find all the
questions in one place on return, ready to answer in a minute.

Most of the plumbing exists: the board's `ask` tool (ADR 0012,
`docs/specs/task-board.md`) returns at once, takes 2–4 options, a recommended
one and a reason, and its questions show in Needs you. What is missing is the
shape of a good question, one calm place to answer them all, and agents that
reliably ask instead of stopping.

## What the person sees

The owner found the first prototypes too busy, so the rule for this feature
is: one line per question, details only on request, one accent colour.

### Questions on the Coordinator page

The Coordinator page's last line, under the "While you were away" words
(kept as they are, with their counts), lists every open question for the
person from the project's tasks:

- Grouped by task, in the Needs you order; the task's name is a small grey
  label above its group.
- One row per question: its text on one line (cut with an ellipsis, the
  whole text on hover and for screen readers) and, at the right, the answer
  that will be sent, which starts as the recommendation, then a chevron.
- Opening a row shows, in the row: the options as capsule rows with their
  one-line consequences, the current one selected; then one grey line with
  the reason and what the agent does meanwhile. Picking an option changes
  the row's answer; nothing is sent yet.
- A question without options or without a recommendation shows **Reply**
  at the right instead, which opens its task.
- Under the groups: one grey line, "Each row shows the answer that will be
  sent. Open a row to change it.", and one accent button, **Send N
  answers**. It answers every question that has an answer shown, on each
  task's board, as the person (`board.answer`), and the rows leave.
- No figures and no tags on this block. Since 2026-12-09 (owner, variant A;
  the tray on the box of 2026-12-08 covered the conversation once a question
  was long) what waits is a warm card in the conversation, after the line
  that was last when it began to wait, and it stays there: the person's
  later lines go under it. A start to confirm waits at its own line; each
  task's approval, review or failure opens at once; the questions asked
  then are one block. No sentence stands over it, and the box stays free.
  While no card is in sight, one slim line over the box, "N waiting" with an
  arrow towards them, brings the nearest into view and focus. A question
  shows up to four lines, then **Show all**; never a tooltip with its whole
  text. The first question opens at once. The answer field grows to six
  lines and scrolls inside. An answer leaves the card and stays as one quiet
  line in its place: the question and the answer, with **Change**. A
  task's own question cards stand the same way in its conversation: before
  the first message after they were asked.
- Rows do not move while the pointer or the focus is in the block; new
  questions join at the end of their group.

### One by one (keyboard)

With the focus on a row: `ArrowDown`/`ArrowUp` move between rows,
`Enter` or `Space` opens and closes one, `Digit1`–`Digit4` pick an option of
the open row. Keys match on `KeyboardEvent.code`. Mod+Enter sends.

### The 30-minute rule (off by default)

Settings > Extras > **Take the recommended answer after 30 minutes**
(`board.take_recommended`, `board.set_take_recommended`, kept in the agent
settings). When on, the schedules clock (every 30 s) answers, as Ovra, each
question for the person that has a recommendation, is not `must_answer` and
waited 30 minutes; the answer names the option and says the person may still
change it. Never applies to approvals. The Coordinator page shows each for up
to a day as one quiet line in the conversation, where it decided: a clock
(tooltip "Decided for you after 30 minutes"), the question and the option,
with **Change** (the other options;
picking one posts the person's note "Changed my answer to b3 (…): …" on the
task's board). No label and no Got it (owner, 2026-12-08). The line does not
fade: gathered at the end and fading, such lines read as spam.

### Settled by the project's rules

Owner's choice, 2026-12-04 (variant C): when a task asks the person a
question with options that is not `must_answer`, the Coordinator reads the
project's rules files (`AGENTS.md`, `CLAUDE.md`; "Remember this" writes the
first) in a read-only run (`agents/roles/coordinator-rules.md`). When one
rule plainly settles it, Ovra answers at once, as Ovra, with the option and
the rule, so the task goes on. The rule must be found word for word in a
rules file (whatever its line breaks), so a question cannot make one up.
The Coordinator conversation gets a `decided` line: the question, the
answer, the rule, and **Change**, which opens the task, where the person
tells it otherwise. Approvals, Keep or Discard and `must_answer` questions
always wait for the person; a project without rules files runs nothing.

### Answering from the Coordinator conversation

The Coordinator's facts list every open question for the person (`Q1`, ...)
with its options. When the person answers in words ("yes, as you
recommend"), it replies `ANSWER Q1=2` and Ovra sends the option as the
person (`answered` line); `must_answer` questions are left for the
person's own press.

### Phone companion

A task with open questions for the person is listed under Needs you
("2 questions"); its page shows one card per question with the options as
buttons (the recommended one in the accent, each with its consequence), and
one tap answers it after the card arms, as approvals do. A question without
options has its own answer field on the card. The phone may read a board
(`board.list`), answer as the person (`board.answer`) and hear
`board.changed`; it cannot post notes or change the 30-minute rule.
Approvals keep today's phone rules. The push is contentless like the others
("An agent has a question for you.", kind `question`); the per-kind
throttle makes a burst of questions one push.

## What agents do

### The `ask` tool grows (`tools.json`, security review)

New optional fields, all text the agent writes and the UI shows; they give
the agent no new reach:

- `consequences`: one line per option (≤120 chars), same count as `options`.
- `meanwhile`: one line, what the agent works on while it waits.
- `waits_on`: one line, what depends on the answer.
- `must_answer`: true for choices that change the goal or cannot be undone;
  never taken by the 30-minute rule.

Other agents read them in the question's board entry ("Leads to: …",
"Meanwhile: …", "Waits on it: …", "Only the person answers this.").

### The prompt rule

Worker and coordinator prompts (`agents/roles/`): when you need the
person's decision, do not stop; `ask` with options, consequences, a
recommendation and why, what you do meanwhile and what waits on it, then go
on with everything that does not depend on the answer; stop only when all
that is left does; set `must_answer` when the choice changes the goal or
cannot be undone.

### What still stops an agent

Permission requests and anything the approval rules ask about (push,
upload, delete, …) stay approvals, outside this feature.

## Steps

1. Protocol, `tools.json` fields, board text, prompt rule (reviewer verdict).
2. UI: the questions block on the Coordinator page, Send, keyboard.
3. 30-minute rule: core timer with a fake clock, Settings switch, Decided
   for you.
4. Phone companion rows and the single push.

## Assumptions

- Questions come from tasks run by a Coordinator (they have a board); a
  session without IDE tools keeps asking in its transcript.
- Workers run without Claude's own question tool (`--disallowedTools
  AskUserQuestion`): it would reach the person as an approval and stop the
  worker. A coordinator already has only read tools; a plain session without
  IDE tools keeps it.
