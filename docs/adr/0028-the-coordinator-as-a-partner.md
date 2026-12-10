# 0028. The Coordinator as a partner: one conversation, a journal, how much it decides

- Status: accepted. The owner approved the recommendations on 2026-12-04
  (`docs/specs/coordinator-partner.md`).
- Date: 2026-12-04
- Amended by: ADR 0038 (groups of projects, read only projects, and Home), ADR
  0042 (one task graph, run by a scheduler, and a living spec per task)

## Context

The project's Coordinator answers each message with a fresh read-only
`claude -p` run that sees the project's facts and the last 12 lines of the
conversation (`docs/specs/coordinator-answers.md`). It starts, follows and
resumes tasks and answers their questions (ADR 0025, ADR 0027), but it does
not remember what was said before those lines, so the person repeats
themselves and it does not feel like talking to one colleague. The owner
asked that the Coordinator become the person's real partner: one ongoing
conversation with the project's memory, plain words, and a setting for how
much it decides alone.

Long agent sessions get worse as their context grows, and compacting it
drops details; a fresh session with a short handoff is the simplest fix
known. A session that keeps all its context in every turn also spends the
person's plan limits faster.

## Decision

- The Coordinator keeps one conversation per project: each message resumes
  the same `claude` session (`--resume`) instead of a fresh run. Its access
  does not change: read-only sandbox, `Read`, `Grep` and `Glob`, no MCP, no
  commands, labels as its only way to act.
- The project's memory is a journal Ovra keeps, not the session's context:
  what the person asked for and decided, which tasks started and how they
  ended. Ovra writes it from what happened (the model never writes it) and
  gives it to every new session with the facts.
- Ovra starts a new session, with the journal and a handoff the old one
  wrote, when the conversation grows past a limit or after a long pause.
  The person sees no break.
- How much the Coordinator decides alone is a per-project setting with three
  positions: Checks with you (named "Asks you" until 2026-12-05, renamed so it
  is not read as the task status), Balanced (the default and today's
  behaviour), On its own. It changes only whether the Coordinator asks before starting a task,
  whether it answers parts' questions itself and whether Ovra keeps finished
  work without the person. It never changes the access level (ADR 0019,
  ADR 0026): what agents may do on the computer stays the access level's
  question.
- At every position the person decides a change of the goal, a step that
  cannot be undone, and any loosening of security; approvals stay the
  person's press.
- Each choice the Coordinator made alone shows as one line with Change.

## Consequences

- The person talks to one partner that remembers; tokens per message go up
  with the conversation, which the session limit and prompt caching bound.
- "Start over" ends the session and the journal: the person asked to forget.
- A wrong self-made choice is visible on its line and can be changed; in On
  its own, finished work is kept only when its check passed.
- `coordinator-answers.md`'s "fresh run per message" no longer holds; the
  labels and their rules (`START_TASK`, `TASK`, `RESUME`, `ANSWER`, `SAY`)
  stay as they are.
