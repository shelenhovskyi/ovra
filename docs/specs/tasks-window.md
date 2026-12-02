# Tasks and Code: one window, two views

> Superseded by `docs/specs/redesign-list.md` (ADR 0020); the window it describes was removed on 2026-12-02.

Step 4 of the UI/UX direction the owner approved on 2026-11-29 (layout A,
"Tasks home, code on demand"; research in the project files,
`research/ui-ux-2026-11-29/6-information-architecture.md`). It builds on the
task view (`docs/specs/task-view.md`) and replaces Focus mode
(`docs/specs/focus-mode.md`), whose screen becomes the home.

## Two views

- **Tasks** is the home: the project's tasks and the open task. No file
  tree, editor, terminal or rail. A project opens in Tasks the first time.
- **Code** is the IDE: files, search, git, editor and terminal. It shows
  code: the Agents column is hidden there until the person shows it ("Show
  or hide Agents", `Alt+Mod+0`, remembered). While it is hidden, a request
  that waits floats over the code's bottom right corner, the same approval
  cards with the same checks, with "Open in Tasks"; New task, a task opened
  from History and the trust card go to Tasks. Decided 2026-11-29 (variant
  A of the Code screen variants, `code-view-variants` in the project files).
- One title bar for both views, with the project switcher, "N needs you",
  Search and Reviews; Tasks leaves out only Code's sidebar toggle and branch.
- A switch **Tasks | Code** in the title bar, in both views, and the command
  "Switch Tasks and Code" (category View) with `Mod+E`. The editor's View /
  Edit toggle moves from `Mod+E` to `Mod+Alt+E`. `Mod+Shift+.` (Focus) goes.
- The view is remembered per browser (`localStorage`, `ovra.view`: `tasks`
  or `code`; Tasks when absent). Someone who had Focus on keeps Tasks; the old `ovra.focus`
  key is dropped.
- Nothing in Code is unmounted while Tasks shows, so open files, drafts and
  terminals stay, as Focus did.
- In Tasks, what an action shows comes over the task instead of switching
  to Code (owner, 2026-12-01: "too many actions take me to Code"): Reviews,
  History, the Audit log, Skills and instructions, a file or diff opened
  from a task (a changed file, a link in the conversation, a saved report,
  Go to file) and the agent browser (Try it). They take the task's place,
  without Code's tabs and terminals, under a bar with **Back to task** (the
  task as it was, with the focus it had; also the command "Back to the
  task") and **Open in Code** (the same thing in Code). A request that
  arrives meanwhile floats over the corner, as in Code without Agents, with
  "Go to its task". Escape closes a view as in Code.
- Only Code's own tools switch to Code: the switch and `Mod+E`, Open in
  Code, Search (`Mod+Shift+F`), Git, Show files (`Mod+Shift+E`). Settings
  opens over either view.

## The Tasks view

Two columns from 720 px, three from 1100 px while the open task has changes; one below 720 px, as in Code's Agents column.

| Column | Content                                                                                                                                                                                                                                                                                                                                                                                          |
| ------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Left   | The task list in sections, **Needs you**, **Working** (queued tasks too), **Ready for review** and **Done**, as on the phone, without counts (the title bar's "N needs you" is the one count): one row per task with its status glyph and what it needs from you (Approve, Answer, Review), a task's workers under it. A row opens the task in the centre; **+** in the header starts a new one. |
| Right  | From 1100 px, **Changes**: the open task's files, those waiting in Reviews for it or its workers, else what it changed in the folder, with their added and removed lines. A file opens over the task: a review in Reviews, a change as its diff. Shown only while the task has some.                                                                                                             |
| Centre | The open task, as in the task view: steps one line each, its approval cards inline, the summary and the decision bar. With no task open: the field for a new task and nothing else (no example tasks).                                                                                                                                                                                           |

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
