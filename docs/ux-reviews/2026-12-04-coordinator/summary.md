# Persona round: the new Coordinator (2026-12-04)

Four personas (newcomer, senior backend developer, developer with ADHD,
security-minded approver) walked the Coordinator-as-partner flow
(`docs/specs/coordinator-partner.md`, ADR 0027, ADR 0028) with the fake
agent's new "Plan" task: steps, a Decided line, two parts that ask their
lead, one gathered question, a settings card. 40 findings, 16 major, no
blocker. Reports: `newcomer.md`, `developer.md`, `adhd.md`, `security.md`.

## Fixed

| Finding                     | Fix                                                                      |
| --------------------------- | ------------------------------------------------------------------------ |
| NEW-1, DEV-3, ADHD-2, SEC-5 | Parts asking for the same settings: one card, one Apply answers them all |
| NEW-10                      | Coordinator row of a settings request says the change, and "Apply"       |
| NEW-4, ADHD-4, DEV-7        | Row counts steps done; a kept or discarded task reads every step done    |
| DEV-10                      | Steps on the text's line, the conversation scrolls below them            |
| ADHD-9 (part)               | `set_steps` calls no longer repeat as conversation steps                 |
| DEV-6, SEC-2 (part)         | Decides: arrow keys, one tab stop, tooltips say access does not change   |
| ADHD-3                      | A task's half-typed reply survives a reload                              |

## For the owner (flow changes)

Asks you proposal not in Needs you (ADHD-1, DEV-4, NEW-8), conversation
order (NEW-3), "Asks you" naming two things (NEW-2, ADHD-5, SEC-10), On its
own over Settings' Keep rule (SEC-1), site requests at Bypass (SEC-4), Keep
with an unsent line comment (DEV-1), Mod+J inside a task (DEV-2), decisions
leaving no trace (ADHD-7, NEW-5, SEC-8). Variants page in the project files:
`ovra/ux-coordinator-2026-12-04/variants.html`.

## Next small fixes

Settings cards on a stopped task (SEC-3), "Ready for review" while a
question waits (NEW-2), Apply arm delay (SEC-7), the asker's name (SEC-6).
