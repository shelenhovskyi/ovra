# 0037. Notes by subject, and lessons the person can discard

- Status: accepted (owner, 2026-12-07; lessons amended by the owner 2026-12-08)
- Date: 2026-12-07
- Amends: ADR 0034

## Context

The Coordinator's notes (ADR 0034) are one flat list of up to 60 lines,
each a preference, decision or fact. As a project grows, lines about the
same thing (deploys, the design, one customer) scatter through the list,
and the Coordinator reads them all each turn. Nothing turns a mistake
into memory either: when a task fails or the person corrects a result
("I asked for slides, not notes"), the next task can repeat it. Agent
memory in other tools (Claude's project memory, Cursor rules, Devin's
knowledge) groups items by topic and lets the person keep or drop what
the agent proposes to learn. The owner chose to build this (spec
`coordinator-smarter.md`, S9).

## Decision

- A note may name a **subject**: `REMEMBER fact (deploys): ...`. Ovra keeps
  it with the note, the Memory page groups notes by subject, and the
  Coordinator's `<notes>` list them grouped, notes without a subject
  first. While all notes fit the notes budget, every turn gets them all;
  reading a subject on demand comes only when they no longer fit.
- A **lesson** is a fourth kind of note: what to do differently, learned
  from a task that failed or a result the person corrected. The
  Coordinator writes it with a `LESSON` line (at most one per answer) and
  Ovra keeps it at once, as with every reversible step (act, then offer
  Undo): its line in the conversation says "Lesson" and has Discard, and
  Discard has Undo. The first version (2026-12-07) waited for the
  person's Keep; the owner changed that on 2026-12-08. A `lesson` line
  from that day stays readable and shows nothing.
- Lessons, like all notes, grant nothing: they are data in the
  Coordinator's prompt, and the person edits or forgets them on the
  Memory page as any note.

## Consequences

- Notes stay readable as they grow, and the person sees what the
  Coordinator learned and drops what is wrong with one press.
- New protocol surface: a note's `subject` and the `lesson` kind
  (`Said::Lesson` stays only so conversations from the first version
  load).
- One more label for the Coordinator to learn (`LESSON`), within its
  prompt budget.
