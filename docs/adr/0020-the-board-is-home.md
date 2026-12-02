# 0020. The board is home: three places

- Status: accepted (owner, 2026-12-01; details in
  `docs/specs/redesign-board.md`); layout amended the same day, see
  "Amendment: the list is home" below and `docs/specs/redesign-list.md`
- Date: 2026-12-01

## Context

The window has two views, Tasks and Code, a Reviews screen, a rail, side
panels, a dock and a status bar (`docs/specs/tasks-window.md`,
`task-view.md`, `focus-mode.md`). A person who only sets tasks and approves
results has to learn where each of these is, and what waits for them is
spread over several. Three redesign concepts were drawn and criticised in
three rounds; on 2026-12-01 the owner chose concept B, "Calm board", and
approved its implementation plan.

## Decision

- The window has three places and nothing else:
  1. **The board**: columns Needs you, Working and Finished; a task is a
     card. The field that starts a task sits at the bottom of the first
     column.
  2. **A sheet over the board**: a task (Conversation, Review, Code), the
     project's code, earlier tasks, or a small view (activity log, skills
     and tools, servers). It covers Working and Finished; Needs you stays.
  3. **The Settings window**, the only modal one.
- There is no Tasks | Code switch and no Reviews screen. Code is a sheet
  (`Mod+E`); a result is reviewed in its task's Review tab; "Reviews" in the
  palette opens the Needs you list (ADR 0022).
- Nothing moves under the pointer. An answered card stays where it was,
  grey and uncounted, until the person leaves the column. No drag and drop,
  no user-made columns, no sorting.
- **The Coordinator is the default way to start a task**: the field sends
  the task to a Coordinator, which works in separate copies. "Work in my
  folder", "Research only" and "One agent, no Coordinator" are under More.
  Agents that cannot coordinate (all but Claude today) start as one worker
  in a copy.
- **A temporary switch** chooses the old or the new UI while the new one is
  built beside the old (phases 1 to 3 of the spec; owner's decision D12).
  It is the one allowed exception to "no flags"; the old UI is frozen from
  phase 3, and phase 4 removes it and the switch.
- In code the new home is `ui/src/home/`: "board" already names the task
  board of ADR 0012 (`ui/src/board/`, protocol `board.*`).

## Amends and supersedes

- **ADR 0005**: direct mode stays, with its lock, baseline and review, but
  is no longer the default way to start; it is "Work in my folder" under
  More.
- Overrides the owner's decision of 2026-11-25 against a board as the main
  content (not recorded in an ADR), by the owner's own choice of 2026-12-01.
- Supersedes `docs/specs/tasks-window.md`, `task-view.md` and
  `focus-mode.md`. They describe the old UI until phase 4 removes it.

## Consequences

- Every task costs one more agent session by default; the owner looks at
  the cost after a week of use.
- With one to three tasks the board is mostly empty. The owner tries it on
  a real project behind the switch, and on a real Mac, before it becomes
  the default.
- A review beside the board is narrow, so under 1440 px the Review tab opens
  with the board hidden.
- Two UIs share one build and the same stores for three phases; a store
  change must keep both working.
- Extensions are a later phase with their own spec (D13). They never add a
  fourth place, a top-bar item, a column or a count of their own.

## Amendment: the list is home (owner, 2026-12-01 23:19 UTC)

After trying the board prototypes the owner switched the layout to concept
C, "List and one task" (`docs/specs/redesign-list.md`). The Coordinator does
most of the work, so it must be the main thing, not a field; a Finished
column added little. What changes in the decision above:

- The three places are now: **the list** on the left (a pinned Coordinator
  row, a warm Needs you group, other tasks in a stable order, Earlier tasks,
  Settings); **the centre**, showing exactly one thing, the Coordinator page
  or one task (header, conversation, a dock with the one next thing); and
  **the Settings window**. A side panel (Changes, Files, Terminal, Preview,
  Activity) opens beside the centre on request and is closed by default.
- There are no columns, cards or sheets. `Mod+N` opens a small "Tell the
  Coordinator" box over the current task; the app opens on the Coordinator.
- The Coordinator conversation is one persisted thread per project in the
  core (protocol `coordinator.*`).
- Still true: no Tasks | Code switch, no Reviews screen, nothing moves under
  the pointer (a decided task settles in place), the Coordinator as the
  default way to start a task with the same options under More, the
  temporary old/new switch, and the consequences above. Code lives in the
  side panel's Files tab and its "whole project" view instead of a sheet.
- The new layout lives in `ui/src/list/`, `ui/src/coordinator/`,
  `ui/src/centre/` and `ui/src/side/`; `ui/src/home/` keeps only its models
  that are not layout until phase 4 deletes the board.

## Amendment: one window (owner, 2026-12-02)

The list window is the only window. The classic window (Tasks | Code, the
Agents panel, Reviews), the board and the temporary switch between them are
removed; a stored choice of either is ignored. Their features that the list
window keeps live in the centre, the side and Settings
(`docs/ux-reviews/2026-12-02-new-window-parity.md`).
