# Tasks and Code: one window, two views

Step 4 of the UI/UX direction the owner approved on 2026-11-29 (layout A,
"Tasks home, code on demand"; research in the project files,
`research/ui-ux-2026-11-29/6-information-architecture.md`). It builds on the
task view (`docs/specs/task-view.md`) and replaces Focus mode
(`docs/specs/focus-mode.md`), whose screen becomes the home.

## Two views

- **Tasks** is the home: the project's tasks and the open task. No file
  tree, editor, terminal or rail. A project opens in Tasks the first time.
- **Code** is the IDE as it is today: files, search, git, editor, terminal
  and the Agents column.
- A switch **Tasks | Code** in the title bar, in both views, and the command
  "Switch Tasks and Code" (category View) with `Mod+E`. The editor's View /
  Edit toggle moves from `Mod+E` to `Mod+Alt+E`. `Mod+Shift+.` (Focus) goes.
- The view is remembered per browser (`localStorage`, `ovra.view`: `code`
  or absent). Someone who had Focus on keeps Tasks; the old `ovra.focus`
  key is dropped.
- Nothing in Code is unmounted while Tasks shows, so open files, drafts and
  terminals stay, as Focus did.
- Whatever shows a file, a diff, Git, Search or History (a changed file in a
  task, Go to file, Find a file) switches to Code first, as leaving Focus
  did, and so do Reviews, History and the Audit log, which show in Code's
  main area. Settings opens over either view.

## The Tasks view

Three columns at full width; the side ones fold away in a narrow window.

| Column | Content                                                                                                                                                                                                                            |
| ------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Left   | The task list: **Needs you** (requests, questions from a task's board, changes ready to decide), **Working**, **Next**, **Done**, one row per task with its status glyph. A row opens the task in the centre. **New task** on top. |
| Centre | The open task, as in the task view: steps one line each, its approval cards inline, the summary and the decision bar. With no task open: the field for a new task and nothing else (no example tasks).                             |
| Right  | **Changes**: the open task's changed files with their added and removed lines. A file opens its diff in Code. Shown only while the open task changed files.                                                                        |

The Agents column's own list and header are the centre's: the same
component (`AgentsPanel`), moved, not a second copy. The approval rules are
the task view's, unchanged: the cards are the one Approvals section, Always
allow is offered as in the IDE (Tasks is the main window now, not a quiet
mode), and the wait before Allow counts again whenever the cards move.

Toasts and notifications behave as in Code; Focus's "hold toasts" quiet
goes with Focus. The "While you were away" line stays, at the top of the
task list.

## Not in this step

Settings (step 5) and the first run (step 6). The rail reduced to five
places and History as its own place come later, when the owner asks.
