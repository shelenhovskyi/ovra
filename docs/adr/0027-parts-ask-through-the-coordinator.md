# 0027. Parts ask the person through their task's coordinator

- Status: accepted
- Date: 2026-12-04
- Amended by: ADR 0042 (one task graph, run by a scheduler, and a living spec
  per task)

## Context

The owner's main goal for Ovra (`docs/vision.md`): the person sets a task,
the agent asks only what it must, and does the rest. In real use the parts
of a task asked the person directly on the board (ADR 0012, B2): several
small questions from several parts, in English, about things the task's
coordinator could settle, and each answer had to be found in the part
that asked. The owner asked that the coordinator manage its parts and that
they stop turning to the person (2026-12-04).

## Decision

- A worker's `ask(to: "person")` becomes a question to its task's
  coordinator. The tool's answer tells the worker so. `must_answer`,
  `done` and the options stay on the question, as the worker's advice to
  the coordinator.
- The coordinator answers it itself when the task, the project, its rules
  or the person's earlier words settle it. Otherwise it asks the person
  one gathered question, in their language, with its recommendation, and
  answers the worker with what the person said.
- The coordinator's answer to a worker's question wakes an idle worker,
  as the person's answer did, and its turn's end tells the coordinator.
- A solo task's worker, which has no coordinator, and a worker whose
  coordinator ended still ask the person themselves, so a question never
  goes to no one.
- Approvals (permission cards), Keep and Discard are unchanged: they still
  reach the person, and only the person answers them.

## Consequences

- The person hears one voice per task. Needs you lists the coordinator's
  questions, not the parts'.
- A question that only the person can answer takes one more turn of the
  coordinator before it reaches them.
- The rules-settle path (`by_rules.rs`) and "take the recommendation after
  30 minutes" now work on the coordinator's questions.
- The `ask` tool's description in `tools.json` is unchanged (security
  code); the worker's role text and the tool's answer carry the change.
