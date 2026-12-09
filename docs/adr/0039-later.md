# 0039. Later: work kept for later, started by the person

- Status: accepted (owner, 2026-12-09: backlog variant A)
- Date: 2026-12-09

## Context

Ideas for later get lost: what a task left out, a proposed task the person
said "Not now" to, a thought while every agent is busy. The owner asked for
a backlog that the person or an agent fills and the person takes work from
(`docs/specs/later.md`).

## Decision

- Each project keeps a list of items for later (title, note, where it came
  from), kept by the core with the project's Coordinator conversation, not
  in the repository. It shows as a "Later" fold in the project's block.
- The person, the Coordinator (`LATER:` lines) and a task's lead (the
  `later` tool) may add items. An item is text only: it grants nothing,
  and an agent's note reaches the task that starts from it as data, never
  as the person's words.
- Only the person starts an item: Start, or asking the Coordinator, which
  then starts it (`TAKE`). ADR 0006's rule that agents start only from a
  person's action holds.
- One exception, as for schedules (ADR 0017): a switch the person turns on,
  off by default, starts the first item when nothing in the project works
  and an agent place is free.

## Consequences

- Agents get one more way to write text the person reads: capped per task
  and per project, escaped as Coordinator text is.
- No priorities, labels or imports: people who need a tracker keep theirs.
