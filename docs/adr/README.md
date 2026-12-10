# Architecture decision records

One decision per file: `NNNN-short-title.md`, numbered in order. Agents read
the relevant ADRs before changing code. Writing a new ADR, or deviating from
one, is a question for a human. Template: `0000-template.md`.

Latest, for the redesign (`docs/specs/redesign-list.md`, which replaced the
layout of `docs/specs/redesign-board.md`):

- [0019](0019-access-levels-and-full-access.md) Access levels per task, and
  full access (accepted).
- [0020](0020-the-board-is-home.md) The board is home: three places;
  amended the same day: the list is home.
- 0021, a project holds several repositories, is not written yet: a later
  phase of the redesign.
- [0022](0022-one-needs-you-list.md) One "needs you" list.
- [0023](0023-ios-simulator-through-xcode-tools.md) The iOS Simulator
  through Xcode's own tools (accepted).
- [0024](0024-bypass.md) Bypass: a level where nothing asks, the
  default for new projects (accepted).
- [0025](0025-the-persons-words-through-the-coordinator.md) The person's
  words reach a part through the Coordinator, unchanged (accepted).
- [0026](0026-task-boundary.md) The task boundary: the sandbox decides,
  not the command's text (accepted).
- [0027](0027-parts-ask-through-the-coordinator.md) Parts ask the person
  through their task's coordinator (accepted).
- [0028](0028-the-coordinator-as-a-partner.md) The Coordinator as a
  partner: one conversation, a journal, how much it decides (accepted).
- [0029](0029-long-runs-owned-by-ovra.md) Long runs owned by Ovra, not
  the agent's process (accepted).
- [0030](0030-the-lead-settles-reviews-on-the-persons-words.md) A task's
  lead keeps or discards its parts' work on the person's words (accepted).
- [0031](0031-extensions-give-data-ovra-draws.md) Extensions give data;
  Ovra draws it, and their own code runs only isolated (accepted).
- [0032](0032-auto-level.md) Auto: Claude's auto mode decides, switches
  widen it (accepted).
- [0033](0033-agent-templates-and-who-does-what.md) Agent templates and
  who does what (accepted).
- [0034](0034-plan-and-memory.md) Plan and memory: notes and a plan the
  Coordinator keeps, the person corrects (accepted).
- [0035](0035-parts-in-the-cloud.md) Parts in the cloud through the
  person's own `claude --cloud` (accepted).
- [0036](0036-code-mode.md) Code mode: agent scripts call Ovra's tools
  through Monty (accepted).
- [0037](0037-notes-by-subject-and-lessons.md) Notes by subject, and
  lessons the person can discard (accepted).
- [0038](0038-groups-of-projects-and-home.md) Groups of projects, read
  only projects, and Home (accepted).
- [0039](0039-later.md) Later: work kept for later, started by the
  person (accepted).
- [0040](0040-the-core-in-a-background-process.md) The core runs in a
  background process of its own, so agents outlive the window (accepted).
- [0041](0041-mcp-apps.md) Ovra hosts MCP Apps and holds the project's
  stdio servers (accepted).
- [0042](0042-task-graph-and-living-spec.md) One task graph, run by a
  scheduler, and a living spec per task (proposed).
