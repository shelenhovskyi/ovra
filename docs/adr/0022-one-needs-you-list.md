# 0022. One "needs you" list

- Status: accepted (owner, 2026-12-01; details in
  `docs/specs/redesign-board.md`); count amended (owner, 2026-12-04)
- Date: 2026-12-01

## Context

What waits for the person is counted in one place today, the title bar's
"N needs you", but the number holds only permission requests, reviews and
the agent browser's site requests. Questions from agents, plans to approve
and failed tasks are left out on purpose and shown elsewhere, and a part's
question to the person is quiet by ADR 0012. A person who trusts the number
can miss the one thing an agent is waiting for. The redesign's rule is "one
honest count" (`docs/specs/redesign-board.md`, Appendix A, rule 4).

## Decision

- There is one ordered list of everything that waits for the person, and
  one count, its length. The top bar, the Needs you column header, the
  window title and the phone all show that number.
- The list holds four kinds, walked in this order:
  1. **approvals**: a tool call, a push, a key, a site, a helper agent;
  2. **questions**: a part's question to the person, a plan to approve, a
     project's own agent settings to look at;
  3. **failed things**: a task or its setup failed, the agent is signed
     out, the check before review or a pull request's check failed;
  4. **results ready for review**.
- A part's question to the person is counted (owner's decision D11), still
  with no sound and no toast of its own.
- A card the person has answered is not counted from that moment, also
  while it is still drawn in the Needs you column (ADR 0020).
- "Next" (`Mod+J`) walks the list once, never lands on a destructive
  button, skips answered cards and ends in "Nothing else needs you."
- Each entry shows how long it has waited.
- For now the list is one pure function in the UI (`ui/src/needs/queue.ts`)
  that the phone's pages use too. Building it in the core, as a `needs`
  protocol domain, is a later step.

## Amendment: the count is of tasks (owner, 2026-12-04)

The list stays one list of entries, walked by Next as above. Its count, and
the Needs you menu's rows, are per task: the top bar, the window title and
the phone show how many tasks something waits in, and the menu shows one
row per task, where its first entry was when the menu opened. A task with
one approval keeps Deny and Allow in its row; a task with several lists each
approval under its name, one line each with what it asks and Deny and Allow
(owner, 2026-12-04: answer them without opening the task), and counts the
rest of what waits ("1 question"), answered in the task. Why: a split task whose three parts asked showed "Needs you · 5"
beside two rows in the task list, and a person looks for the missing ones
(review against the ux-interface-design skill, 2026-12-04).

## Amends

- **ADR 0012** and `docs/specs/task-board.md`, "Questions for the person":
  a question to the person stays quiet (no toast, no desktop notification)
  but is no longer outside the count; it is an entry of this list and a
  card under Needs you. Nothing else about the task board changes: it
  still grants nothing.
- The "One count" of `docs/specs/task-view.md` (requests, reviews and
  browser asks) is replaced by the list above.

## Consequences

- The number grows for the same work, since questions and failures now
  count. The warm colour is kept for what waits, so it stays readable.
- Desktop and phone agree because they share one function, not by
  construction; a second client would have to copy it until the list moves
  into the core.
- A talkative agent can raise the count with questions. The task board's
  limits (10 entries a minute, 200 a task) are the bound.
