# New window parity walk (J2), 2026-12-02

Phase C2, step J2 of `docs/specs/redesign-list.md`: every row of
`redesign-board.md` section 5 tried in the new window (list, centre, side),
headless daemon with the fake agent, 1440x900 and 1100x700, both themes.
Besides the walk, the palette's command list was compared between the
classic window, the board and the new window.

Marks: **ok** reachable and works; **fixed** missing before this walk, fixed
with it; **open** still missing or wrong, listed under "Open" below.

## What was missing and is fixed

The new window is assembled from areas written for the board, which open
"sheets" (a task on a tab, the project's Code, Earlier tasks, the small
views). The new window drew none of them, so every way in that ends in a
sheet did nothing visible:

| Way in                                                                                                                                       | Before                                                                                            | Now                                                                                                                                             |
| -------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Earlier tasks button in the list, palette "Earlier tasks"                                                                                    | nothing (no command registered)                                                                   | Earlier tasks in the centre; picking a task or the Coordinator puts it away                                                                     |
| Palette "Activity log", "Skills and tools", "Servers"; Settings' Skills and Servers buttons; Access > Activity log                           | nothing                                                                                           | the view in the centre                                                                                                                          |
| Next (`Mod+J`), the Needs you list, a toast's Show/Review, the dock's "Review <part>", the task menu's tabs, "Open review" in a task's files | nothing                                                                                           | the task (or the part) in the centre, the side on the matching tab (Changes, Files, Preview, Terminal)                                          |
| `Mod+Shift+F`, `Mod+Shift+H`, `Ctrl+Shift+G`, `Mod+O`, `Ctrl+\``, file and git commands (about 45 palette commands)                          | absent until the side's Files tab was opened once: the panels that register them were not mounted | always there: the window mounts the project's one Code (hidden) and the side's Changes, Files and Terminal tabs of the project show it in place |
| Go to file (`Mod+P`)                                                                                                                         | opened the file out of sight                                                                      | the side over the whole window on the project's files, with the file                                                                            |
| A file link in an answer                                                                                                                     | nothing                                                                                           | the same as Go to file                                                                                                                          |
| Search or run: tasks by name, "New task <text>", "Send <text> to <task>"                                                                     | missing (only the board had them)                                                                 | listed, as on the board                                                                                                                         |
| Right click (or the menu key) on a task row                                                                                                  | nothing                                                                                           | Open, Stop (while it works), Archive                                                                                                            |
| The project's own Claude settings wait for trust                                                                                             | no way to decide in the new window                                                                | the trust card at the top of the Coordinator page                                                                                               |
| Toasts                                                                                                                                       | over the task dock, covering Allow                                                                | over the list, above Earlier tasks and Settings                                                                                                 |
| First run, step 3                                                                                                                            | "Open the board without a task"                                                                   | "Open the project without a task"                                                                                                               |

The side's project Changes tab showed a second Git panel next to the one in
the Code; its commands replaced the Code's and vanished when the tab closed.
It now shows the Code with its Git pane.

## Section 5 rows

| Row                                                                | Mark       | Where in the new window                                    |
| ------------------------------------------------------------------ | ---------- | ---------------------------------------------------------- |
| 1.1 Window frame: count, search or run, project switcher, Settings | ok         | Top bar                                                    |
| 1.1 Views as tabs (History, Audit log, Skills, Servers)            | fixed      | Centre (palette, Settings, list foot)                      |
| 1.1 Connection states, restart page                                | ok         | Whole-window message (`WindowState`), as the board         |
| 1.1 Context menus, tooltips, themes                                | fixed      | Row menu added; themes in Settings > General               |
| 1.2 Start screen, projects, folder browser                         | ok         | First run; project menu; `Mod+O`                           |
| 1.2 Trust card                                                     | fixed      | Coordinator page                                           |
| 1.3 Task list, sections, row state, parts                          | ok         | List: Needs you, Other tasks, part rows                    |
| 1.3 New-task box, modes, pickers, `@`, `/`, start blockers         | ok         | Coordinator page dock, Options; `Mod+N` box over a task    |
| 1.3 Billing line, capacity, resources                              | ok         | Extras switch, as the board                                |
| 1.3 Things to check                                                | open       | See 1                                                      |
| 1.3 Keep awake                                                     | ok         | Settings > General                                         |
| 1.3 History, archive, interrupted                                  | fixed      | Earlier tasks; row menu Archive; task menu Archive         |
| 1.3 Leftover copies, worker setup                                  | ok         | Settings > General > Copies                                |
| 1.4 Header, details                                                | ok         | Centre header, task menu (…) > Details                     |
| 1.4 Transcript, steps, live line, errors, jump                     | ok         | Centre                                                     |
| 1.4 Reply box, queued messages, side question                      | ok         | Dock "Message the agent"                                   |
| 1.4 Plan bar, resume, research, Try it                             | ok         | Dock boxes (`task/footer.ts`)                              |
| 1.4 Checkpoints                                                    | not walked | The fake agent makes them only in a folder task            |
| 1.4 Parts of a parent                                              | ok         | Part rows in the list, "Review <part>" in the dock         |
| 1.4 Agent's browser, terminal                                      | ok         | Side Preview and Terminal (task's copy)                    |
| 1.4 Links in answers                                               | fixed      | Side Files (task's copy or the project)                    |
| 1.5 Approvals, Always allow, deny and explain                      | ok         | Dock approval box; Needs you list                          |
| 1.6 Review: states, Keep, Discard, Ask, Undo, summary              | ok         | Side Changes + decision bar                                |
| 1.6 Hunks, comments, last step, risk order                         | ok         | Side Changes                                               |
| 1.6 Check, main moved, conflicts                                   | not walked | Code from R2/R4b; the fake agent runs no checks            |
| 1.6 Pull request, second opinion, attempts                         | ok         | Review > More                                              |
| 1.7 Task board                                                     | ok         | Parts                                                      |
| 1.8 History                                                        | fixed      | Earlier tasks; Search or run                               |
| 1.9 Audit log                                                      | fixed      | Centre (palette); per task: side Activity                  |
| 1.10 Skills, Teach, tool servers                                   | fixed      | Centre (palette, Settings > Agents)                        |
| 1.11 Agent browser                                                 | ok         | Side Preview                                               |
| 1.12 Dev servers                                                   | fixed      | Side Preview of the project; palette Servers               |
| 1.13 to 1.15 Tree, viewers, editor, tabs, split                    | fixed      | Side Files of the project (Full)                           |
| 1.16 Language servers, problems                                    | ok         | Code footer in the side                                    |
| 1.17 Search in files                                               | fixed      | `Mod+Shift+F` -> side Files, Search                        |
| 1.18 Git                                                           | fixed      | `Ctrl+Shift+G` or side Changes of the project              |
| 1.19 Terminal                                                      | fixed      | `Ctrl+\`` -> side Terminal of the project (Full)           |
| 1.20 Palette, keyboard                                             | fixed      | Tasks and Ask agent rows; panel commands always registered |
| 1.21 Notifications, toasts                                         | fixed      | Over the list                                              |
| 1.22 Settings                                                      | ok         | Five groups                                                |
| 1.23 Phone                                                         | ok         | Settings > Devices                                         |
| 2 States, one count                                                | ok         | Warm Needs you group, top bar count                        |
| 3 Levels, rules, Always allow                                      | ok         | Access chip in the headers, Settings > Access              |
| 3 Protected paths, direct mode, research, plan first               | ok         | Box Options                                                |
| 5.1 Several repositories                                           | ok         | Extras                                                     |
| 5.2 Remote machines                                                | open       | See 2                                                      |
| 5.4 Schedules, 5.5 Second opinion, 5.6 Attempts                    | ok         | Extras; Review > More                                      |
| 5.8 Side questions                                                 | ok         | `/btw` in the dock                                         |
| 5.12 Accounts                                                      | ok         | Settings > Agents; palette                                 |
| 5.13 GitHub issues as context                                      | ok         | `@` in the box                                             |
| 5.13 Git agent actions, Write tests, What's new                    | fixed      | Git pane (now always registered)                           |

## Open items, closed the same day

1. **Things to check**: the Coordinator page names what the setup check
   found ("This can get in the way of tasks: …", Check setup) and shows the
   ANTHROPIC_API_KEY warning once, until Got it.
2. **Machine in the project menu**: "Open on a remote machine…" leads to
   Settings > Remote machines; a remote window keeps its "on <name>" chip.
3. **The Code in a narrow side**: below 640 px the panes sit above the
   editor instead of beside it.
4. **"Part of “name”"** no longer has the button's gap inside the quotes.
5. **Earlier tasks** says of a task still in the list what the list says
   (a Coordinator whose parts work reads Working, not Stopped).
6. The side's close button on its own row: left to the side track (it wraps
   with the width buttons by design of `.row`).

## Found by the bug hunt, closed after

1. **Running dev servers**: the Servers sheet lists what was started under
   the definitions, with status, Output, Restart and Stop (the classic
   window's Servers dock, framed by the sheet).
2. **The agent browser**: Agent browser (Mod+Shift+B) and Try it show it in
   the centre, with the address field, the navigations to allow and the
   element picker; Hide or Escape closes it, and going to another task or
   the Coordinator hides it.
3. **Project settings off or changed**: while the trust card is folded, the
   Coordinator page says so in one line ("This project's own Claude settings
   are off until you trust them"), and Check and trust… opens the card. The
   notes now sit in the conversation's column.
