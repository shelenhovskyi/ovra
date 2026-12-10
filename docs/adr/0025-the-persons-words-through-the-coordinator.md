# 0025. The person's words reach a part through the Coordinator

- Status: accepted. The owner asked for it on 2026-12-04; it is a security
  loosening the owner chose.
- Date: 2026-12-04
- Amended by: ADR 0042 (one task graph, run by a scheduler, and a living spec
  per task)

## Context

A part of a task takes only the person's own words as their approval: its
lead's words, and anything another agent writes, are never a permission
(`agents/roles/worker.md`, ADR 0012). The Coordinator conversation could
pass a message on only to a task's lead (`TASK T<n>`), which retold it to
the part in its own words. So when the person wrote "yes, copy those files
into the project" to the Coordinator, the part refused: it saw the lead's
retelling. A question marked `must_answer` could not be answered from the
conversation at all. The owner found the Coordinator could do nothing for
them and asked that their message, passed on word for word, count as
theirs.

## Decision

- The Coordinator's answer may name one part of a task it started:
  `TASK A<n>`. Ovra sends that part the person's message, unchanged and
  marked as the person's (`MessageFrom::Person`), as it sends a lead with
  `TASK T<n>`: now if the part is idle, after its turn if it works.
  Only a part that has not ended, of a task that has not ended and whose
  lead has not ended, gets one: an ended part or lead goes on only through
  `RESUME`, at its own access level (amended by ADR 0032: it was kept
  below Full access and the box's level). `TASK T<n>` follows the same
  rule for a lead.
- The answer may name one open question for the person, on a task the
  Coordinator started that has not ended: `SAY Q<n>`. Ovra
  answers it on the board as the person, with the message's text
  unchanged. That includes a `must_answer` question: the words are the
  person's own.
- The model only picks the label. It never writes the text that goes on,
  and a message with `@` items goes nowhere but a task of its own.
- The conversation shows each pass-on ("Passed on to …") and each answer
  ("Answered …: <the message>"), so the person sees where their words went.
- Permission requests, Keep, Discard and "Always allow" still need the
  person's press in Ovra; a message passed on grants nothing an agent's
  own tools would not ask for.

## Consequences

- The Coordinator can route a message to the wrong part or question. The
  words stay the person's, the line shows where they went, and the person
  can correct it in that task.
- A part may now act on a permission it takes from text (for example
  writing outside its copy when its prompt says to ask the person first)
  because the Coordinator routed the person's message to it.
