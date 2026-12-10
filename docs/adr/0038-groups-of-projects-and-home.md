# 0038. Groups of projects, read only projects, and Home

- Status: accepted (owner, 2026-12-09)
- Date: 2026-12-09
- Amends: ADR 0028 (the Coordinator as a partner)
- Amended by: ADR 0042 (one task graph, run by a scheduler, and a living spec
  per task)

## Context

A Coordinator belongs to one project and reads one folder (ADR 0028).
The owner's products span several repositories (spark: an app, a client
library, a backend), and he had no place to talk about them together,
about everything at once, or about an idea with no folder yet. One
Coordinator for all open projects was dropped on 2026-12-04 because it
would have replaced the projects' own Coordinators. Agents also need to
read a repository (a backend) they must never change. The owner picked
"Home and groups of projects" on 2026-12-09 and approved the prototype.

## Decision

- **Groups** are kept by the core: a name and an ordered list of
  projects; a project is in at most one group. A group has no tasks and
  no shared tasks: each project keeps its own Coordinator and tasks.
- **A group's Coordinator** and **Home** are Coordinators without a
  folder of their own. They read the files of the projects they cover
  (the group's, or every project for Home), read only as a project
  Coordinator does, and hand asks to the projects' Coordinators, which
  start the tasks as if the person had written to them. They keep their
  own conversation, notes and plan in Ovra's data. They start no task
  themselves and never write.
- **Read only** is a project setting inside a group. Ovra keeps a clean
  copy of the default branch, fresh by fetch, for agents to read; at
  every level, Bypass included, nothing writes, commits, merges, pushes
  or starts a task there. The one way in is the person's own press on
  "Start a task in <project>", which starts one task that may write.
  Turning Read only off is the person's switch. This narrows access, so
  it needs no ask.

## Consequences

- Coordinators are keyed by project, group or Home; their protocol
  (`coordinator.*`) gains the group and Home keys.
- The list and the phone draw groups from the core.
- Multi-repository tasks (ADR 0018) stay as they are and are not offered
  inside groups.
- Read only adds refusals to the policy that no level or rule lifts.
