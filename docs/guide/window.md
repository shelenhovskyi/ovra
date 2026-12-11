# Where things are in the window

Ovra has one window: the top bar, the task list on the left, the open page
in the middle and the side panel on the right. Cmd is Ctrl on Windows and
Linux. Settings > Keyboard lists every shortcut.

## Top bar

From left to right: the project's name and its menu, its git branch with what it has not
done yet in words, such as **dev · 1 changed · 1 to push** (press it for
**Commit…**, **Push**, **Pull** and **Switch branch…**; with nothing waiting
it opens the branch menu), **Needs you**
(only while something waits for you; Cmd+J goes to the next one), **N
running** (only while agents run; **Stop all** in it stops every task and
command, and its Undo lets the tasks go on), **Search or run** (Cmd+K: files,
commands and tasks) and **Settings** (Cmd+,).

## Task list

- **Home** at the top: the Coordinator over all your projects.
- One block per open project, its **Coordinator** row first, then its
  tasks; what waits for you is marked warm. Each project's card has a faint
  tint of its own colour, and its mark is the app's icon when Ovra finds one
  in the repository (iOS, Android, Flutter, Tauri, a web favicon), else two
  letters no other open project has. Finished tasks fold into **N
  done**; archived ones are under **Earlier tasks**.
- **Later · N** under a project's tasks keeps work for later: the clock
  button beside Start (or Alt+Enter) puts what you typed there instead of
  starting it, and so does **Not now** on a task the Coordinator proposed.
  Press a row for Start, Rename…, Move to top or Drop (with Undo); drag rows
  to reorder. Only you start an item.
- A task with several agents shows them under its row; pressing one opens
  its conversation in the middle, and its header's arrow goes back to the
  task.
- A task's icon says what kind of work it is (a bug fix, an improvement, a
  review…); hover it to read the kind. Ovra picks it from the task's name.
- Right-click (or More) on a task: Open, Change icon…, Stop, Undo keep,
  Start again (a new task from its first ask), Archive. Or ask the
  Coordinator ("stop the login task", "archive it"). On one of a task's
  agents: Open, Stop; any other row offers what a press on it does.
  Archive takes a task with all its agents, and a task comes back from
  Earlier tasks with them. On a project:
  Rename, Icon and colour… (a symbol, an emoji, your own picture, the
  letters, and the card's colour), Take out of the group, Close project.
- At the foot: **Open a folder…** adds a project, **New group…** groups
  projects.
- Cmd+1 to Cmd+9 open the rows of the open project's block: 1 is its
  Coordinator, then its tasks in order (Cmd+Alt+1 to 9 in a browser tab).
- Cmd+B hides the list; dragging its edge narrow folds it to icons.

## Coordinator page

The project's conversation with its Coordinator, who answers questions,
does small work itself and starts tasks.

- The box: type what you want and press Cmd+Enter. **@** adds a file or an
  issue, **/** opens commands and templates, a message that starts with
  **!** runs a shell command yourself. The eye lets the agent see what you
  have open. By **Start**: the run settings (model, effort, account) and
  how the task runs (agents, one agent, in your folder, research only).
- Cmd+N opens a small box to tell the Coordinator something from anywhere.
- Questions, approvals and starts that wait for you are warm cards in the
  conversation, where they were asked; your later lines go under them. While
  none is in sight, **N waiting** over the box brings the nearest one into
  view. To change an answer you gave, right-click it (or Shift+F10 on it)
  and pick another option.
- After a break of ten minutes or more, **While you were away** sums the
  tasks that finished, failed (and why) or turned ready meanwhile, with one
  button for the next step: what needs you, the failed task, or **Look**.
  A failure it names gets no toast of its own. The phone's Coordinator
  shows the same.
- More: **Set up the Coordinator…** (plan, how much it decides alone, quiet
  hours, speed, agents at once, team, your agents), **Plan and memory** or
  **What it remembers**, **New conversation**, Find, Copy or Save as
  Markdown.

## Task page

- The header: the task's name, its state, its access chip (press it to
  change this task's level) and **Changes N**.
- The conversation with the task's lead; the reply box works like the
  Coordinator's. Approvals and questions show as cards in it.
- A conversation longer than three screens has ticks at its right edge:
  grey for your messages, warm for what waits for you, red for errors.
  Press one to go there. The Coordinator's conversation has them too.
- A tool server's own screen (MCP Apps, stdio servers in `.mcp.json`)
  shows under the call that brought it, with **Reload** and **Hide
  screen**. Where the network is limited, press **Show screen** first.
  A tool call the screen makes asks on a card, like the agent's own.
- When the work is done: **Keep**, **Discard** or **Show changes**
  (Cmd+Shift+K keeps, Cmd+Shift+D shows changes). See
  [Keep, Discard and Undo](keep-and-undo.md).
- More: **Details**, **What it did without asking**, **Rename…**,
  **Terminal**, **Preview**, **Continue in terminal**, **Push and open a
  pull request…**, **Next task on top of this…**, **Start again**, Find,
  Copy or Save as Markdown, **Copy link** (desktop app), **Archive**.

## Side panel

Cmd+Alt+B shows or hides it; Cmd+Shift+Enter widens it. Its rail has the
task's tabs first, then the project's under a line. The rail's menu hides
tabs you do not use.

- The task's: **Changes**, **Commands**
  (its agents' commands and terminals), **Preview** (a dev server or page),
  **Logs** (once something writes them), **Data** (when the folder has a
  database), **Activity** (what it did without asking, what left this
  computer), **Monitor** (with Resource usage on in Settings > Extras).
- The project's: **Files**, **Git** (commit, push, branches), **Terminal**
  (your own shells), **Simulator** (iOS projects on a Mac).
  Beside a task whose agent works in a copy of its own, Files, Git and
  Terminal show that agent's folder (a blue dot on the rail); the switch
  in the side's head goes back to **Project** or picks another agent.
- With **Run tests from the editor** on (Settings > Extras), a ▶ beside
  each test in the editor, and one on line 1 for the file, runs it with
  the project's runner in a new terminal tab under the editor. It turns
  green or red when the run ends; a red test offers **Fix**, which starts
  a task with the test's output.

## If Ovra quit unexpectedly

The next time it opens, a line at the top says **Ovra quit unexpectedly**,
with **Copy report**: the report holds what went wrong in Ovra and in its
window, without secrets and with your home folder written as `~`. Paste it
into an issue if you like; Ovra itself sends it nowhere. The reports stay in
the `crashes` folder of Ovra's data folder, the newest ten.

If Ovra quits twice in a row while opening, it opens the next time without
extensions and without bringing back your editor tabs, and the line says so.
The time after that it opens as usual.
