# 0030. A task's lead keeps or discards its parts' work on the person's words

- Status: accepted. The owner approved this widening of the lead's reach on
  2026-12-04.
- Date: 2026-12-04

## Context

In a task's conversation the person wrote, in their own language, "reject
the read-redmine part". The task's lead answered that only the person can
keep or discard work and Ovra does not let it: `request_review` said "Only a
person approves, rejects or merges." The person had to open Review and press
Discard themselves, a step by hand for something they had already said
(`docs/vision.md`). ADR 0025 already treats the person's words, passed on
unchanged and marked as theirs (`MessageFrom::Person`), as theirs.

## Decision

- The lead gets one more IDE tool, `settle_review {agent_ids, decision:
  keep | discard}`. The core, not the model, checks the condition:
  - the caller is a task's lead and each named part is its own, in the
    task's project, with work that asked for review and is open;
  - the person wrote in the lead's conversation after each named item was
    ready (its agent asked for review, or its turn ended): a message Ovra
    marks as the person's, never one from the lead, a part or Ovra;
  - those words came from the computer: the phone may not Keep or Discard
    (ADR 0014), so words written there settle nothing;
  - those words settled nothing that way yet: one message of the person's
    settles the parts that one keep call and one discard call name (so
    "keep A, drop B" takes two calls), and a later item needs later words
    (amended 2026-12-05, owner's decision; it was one call per message);
  - a refused call settles nothing and leaves the words standing.
- Keep goes through the person's own Keep (merge rules, its checks, no
  commit, Undo until a commit takes the files in), Discard through the
  person's own Discard. Each is logged as `coordinator_kept` or
  `coordinator_discarded`, with the person's words redacted as notes are,
  and the lead hears that it did it on the person's words.
- What the person must look at stays theirs: protected files, git hooks or
  config, and, for a keep, files the project changed too that do not merge.
  Work across repositories stays theirs too. The tool never commits, never
  includes protected files and loosens nothing.
- What Ovra remembers of the person's words lives in memory only: after a
  restart, the person's next message counts, for items ready before it.

## Consequences

- "Keep it" or "drop the read-redmine part" in the task's conversation is
  enough; Review still shows the decision and its Undo.
- The lead picks which parts the words name. A wrong pick is undone like
  the person's own (Undo for a keep; a discarded part's diff goes back to
  it with the next comment), and the activity log shows the words it acted on.

## Amendment 2026-12-08 (owner)

- The person's words are their yes to the part's protected files too
  (CLAUDE.md, AGENTS.md, agent settings): the lead's Keep takes them in
  whole, at any level. Blocked files still never land; git hooks or
  config still wait for the person below Auto.
- At Auto and above the lead reviews its parts' work itself: it keeps or
  discards without the person's words, past the check and test warnings
  it read; a clash that does not merge still waits. Ovra's own keep takes
  protected files in at Auto and above.
