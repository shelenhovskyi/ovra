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
- the task is over without anyone stopping it: its agents all stopped by
  themselves and were left alone for a day (`tasks::over`, the same rule
  that removes its copies). Before, such a question (a lead's "Sign in to
  Claude again" after one expired token) waited in Needs you for weeks;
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

Not in this: sending the state from the core with each task; E below
plans it.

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
- A lead's (or a solo task's agent's) report `## Needs you` is read once,
  by the core, which puts each item on the board as a question (an item too
  long for an entry is cut, never left out). The window draws that Needs you
  only from the board: the cards at the end of the conversation ask each
  item and answer it by its id. The report draws no cards of its own; an
  older one folds read only under "Asked". A part's report, whose Needs you
  goes to its lead, keeps its own quiet cards.

Typed words without a quote settle no question by themselves (owner
2026-12-11: "repeat my questions" closed the first and, at the turn's end,
the rest, while the lead said three still waited): the lead withdraws what
they settled, and the questions left close when its turn ends only if its
answer has no `## Needs you`; one that does (new items, or only `Still
waiting: N earlier.`) keeps them, and the window draws their cards under
it. Not built yet (owner 2026-12-10: wait for the task graph ADR, which
owns the orchestration data model): E and F below are the plan.

One channel per turn (owner 2026-12-11): a turn that asked the person with
a tool (`ask`, `request_settings_change`, found by the question ids their
results name) puts its report's `## Needs you` on no card, whatever its
words; the lead hears so with its next message and asks anything else
with `ask`. Before, a report that said the `ask` again in other words made
a second card that the answer on the first never closed.

A card made from a report carries the report's words before its
`## Needs you` (`Choices.context`): the Coordinator's conversation shows
them once above that report's cards, folded to three lines, so a card
that names ids (G-10, D-167) says what they are where it is answered.
After the person's answer asks back ("what is this?"), the lead's
explanation and its question asked again come to that place together.

## E. The core sends a task's phase (planned)

Each task in `orchestration.list` carries its `phase`, and
`orchestration.phase` says when it changes:

- `works`: a session of the task (lead, parts, tasks it started elsewhere)
  is at work by A, other than only waiting in the queue;
- `queued`: what is at work only waits for a place;
- `settled`: nothing is at work.

The window takes "the task still works" from it (`AgentSessions.taskWorks`,
`taskStatus`). The core sends a change only when the phase changes, not on
each session state, so it costs one event per real change.

## F. What orchestration knows survives a restart (planned)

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
