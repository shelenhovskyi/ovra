# One truth for task states and questions

Status: building (owner, 2026-12-10: "fix everything" on the flow audit,
https://claude.ai/artifact/UTc7CXgKDmR6E6Cdmm3Wu9).

The audit found the same truth counted in several places, each with its own
rules: whether a task still works (seven places), whether a question to the
person is open (five), two parsers of a report's `## Needs you`. A question
closed only by an answer, so it outlived the work it was about, and some of
what settles questions lived in memory only.

## B. A question to the person ends with its work

A question to the person on a task's board is open, answered, or withdrawn
(an answer that starts with `Withdrawn:`). Ovra withdraws it, with its
reason, when:

- the person stops the task (its Stop, the Coordinator's `STOP`) or archives
  it: nothing works on it any more, so it asks nothing;
- the asker's newer report asks the same thing again: the newer card stands.

A task that goes on again asks anew what it still needs. What links a lead's
report to its questions (`Board.from_report`) is saved, so a restart no
longer leaves them waiting.

A lead's report whose `## Needs you` adds questions while an earlier one of
its questions still waits puts the new ones on the board too (before: the
whole report was left out, so Needs you, the count and the phone missed
them). Only a question it already has on the board is not asked twice.

## A. One rule for "the task still works"

A task still works while any of its sessions (lead and parts) is queued,
being prepared, starting, on a turn or waiting for an approval, or idle
with work left in the background (a watch is no work), or waits for its
plan's limit to reset. The core has one function for it
(`orchestration::state::works`) that the Coordinator's reports and the board
use; the window has one (`kit/status.ts`, `taskWorks`) that the task list,
Needs you, the notifier and the decision bar use. Both are checked against
one table of cases (`docs/specs/flow-state.cases.json`), so they cannot
drift apart.

Since 2026-12-10 the core also sends each task's phase (E below), so the
window no longer applies the rule to a task's sessions itself.

## C. Who did what

Commits Ovra makes for a task (Keep, Upload, an agent's push) already end
with an `Ovra-Task:` trailer naming the task (`docs/guide/keep-and-undo.md`),
but they carry the person's git name, and a lead read the git author as the
person's own work. The lead's role text now says that commits with the
trailer are Ovra's, made for a task: never take the git author for who did
the work.

## D. A question is the core's object

Owner, 2026-12-10, items 1, 5 and 9 of the root-cause list
(https://claude.ai/artifact/Fp79tddeYxtQXqtqAmkAF8): questions to the person
were text, matched by quotes, and worked out in several places.

- A question is a board entry with an id. Where it stands (open, answered,
  skipped, withdrawn) is read in one core function (`board::stands`), by its
  first answer.
- The core lists the questions that wait for the person (`open_for_person`)
  in `board.list` and in every `board.changed`. The window, Needs you, the
  task list and the phone show that list and work out none of it; parts
  asking for the very same settings are listed once, by the core.
- A reply the person writes to one question (Answer in reply) carries that
  question's id (`agents.send`, `answers`): the core answers it on the board
  with those words. Quotes still settle a question only for words typed
  without it.
- A lead report's `## Needs you` is read once, by the core, which puts each
  item on the board as a question that names the report it came from
  (`report`, the message's place in the lead's transcript). The window draws
  that report's cards from those questions.

## E. The core sends a task's phase

Each task in `orchestration.list` carries its `phase`, and
`orchestration.phase` says when it changes:

- `works`: a session of the task (lead, parts, tasks it started elsewhere)
  is at work by A, other than only waiting in the queue;
- `queued`: what is at work only waits for a place;
- `settled`: nothing is at work.

The window takes "the task still works" from it (`AgentSessions.taskWorks`,
`taskStatus`). The core sends a change only when the phase changes, not on
each session state, so it costs one event per real change.

## F. What orchestration knows survives a restart

The orchestration state is saved in parts on each change already; what got
lost after a restart were fields kept only in memory. The lead's own state
(reports held for the Coordinator, what each task was last reported as,
which leads owe the person a reply, which parts asked for review or were
answered) is saved as its own part and read back on start. Timers are not
saved: a held report is said at the first look after the restart.

## Assumptions

- Withdrawn questions stay on the board as history; the conversation shows
  them as withdrawn, not as waiting.
- An answer the person writes after the stop goes to the Coordinator as a
  new line (it may resume the task); it no longer settles the old card.
