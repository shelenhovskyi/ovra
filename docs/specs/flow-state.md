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

Not in this: sending the state from the core with each task. Session states
change far more often than tasks; the shared table keeps the two in step
without an event per state change.

## C. Who did what

Commits Ovra makes for a task (Keep, Upload, an agent's push) already end
with an `Ovra-Task:` trailer naming the task (`docs/guide/keep-and-undo.md`),
but they carry the person's git name, and a lead read the git author as the
person's own work. The lead's role text now says that commits with the
trailer are Ovra's, made for a task: never take the git author for who did
the work.

## Assumptions

- Withdrawn questions stay on the board as history; the conversation shows
  them as withdrawn, not as waiting.
- An answer the person writes after the stop goes to the Coordinator as a
  new line (it may resume the task); it no longer settles the old card.
