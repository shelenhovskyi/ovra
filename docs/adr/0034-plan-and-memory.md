# 0034. Plan and memory: notes and a plan the Coordinator keeps, the person corrects

- Status: accepted (owner, 2026-12-06)
- Date: 2026-12-06
- Amended by: ADR 0037 (notes by subject, and lessons the person can discard)

## Context

The Coordinator remembers a project through a journal Ovra writes and a
handoff the old session writes (ADR 0028). The person cannot see either,
and the only way to correct them is Start over, which forgets everything.
The owner also asked for a place that shows the final goal, the plans,
what is done, what was dropped and why. Tools that keep such boards by hand
(Linear, GitHub Projects) depend on people updating them; tools with agent
memory (Claude, Cursor, Devin) show it and let the person remove items.
In Ovra every manual step is a bug (`docs/vision.md`).

## Decision

- Each project has **notes**: short lines (preference, decision, fact)
  the Coordinator writes with a `REMEMBER` label, kept by Ovra with the
  conversation, given to every new Coordinator session in `<notes>` marks.
  The person sees them on a page, and can edit, forget or turn one into a
  rule in `AGENTS.md`. Editing or forgetting ends the kept session, so the
  next one starts from the notes as they are.
- An opt-in **plan** lives in `.ovra/plan.md`: a goal, stops, and what was
  not taken with why. The Coordinator changes it only with `PLAN` and
  `DROP` labels; Ovra writes the file and shows each change as a line with
  Change. Agents never write the file. A task's lead gets the goal and its
  stop; parts get nothing.
- The plan is drawn as one metro line on a Plan page, beside Memory. No
  dates, estimates or percentages.
- Notes and the plan grant nothing: they are data in the Coordinator's
  prompt, like the journal, and its access does not change.

## Consequences

- The person can see and correct what the Coordinator knows, one line at
  a time, instead of only starting over.
- A Coordinator turn reads up to about 2,500 more tokens (notes and the
  plan), cached with the rest of the prompt.
- Two new labels for the Coordinator and a new protocol surface
  (`coordinator.notes`, `forget`, `unforget`, `note_edit`, later `plan.*`).
- `.ovra/plan.md` is a project file: it shows in git and the person may
  commit it or ignore it.
