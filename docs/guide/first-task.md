# Your first task

This page takes you from an empty window to a change you have kept. It
assumes Ovra is running (see the [README](../../README.md#try-it)).

## 1. Install Claude Code and sign in

Ovra does not do the work itself. It runs Claude Code, the `claude` command
line program, on your computer, with your own Claude account. Ovra never
sees your password or your sign-in.

The first run has three steps: an agent, a project folder, the first task.
If `claude` is not installed, the first step shows how to install it. Sign
in once by running `claude` in a terminal; Ovra checks again by itself.
Signing in to the Claude desktop app or claude.ai does not sign in the
`claude` program.

Gemini CLI and Codex can work too (Settings > Agents). Claude is the one
that coordinates.

## 2. Open a project

Choose the folder with your code, or let Ovra make a new one. Later,
**Open a folder…** in the **+** menu at the foot of the project rail adds
more projects. Each open project is a mark on the rail; beside it, the
picked project's **Coordinator** comes first, then its tasks.
In the desktop app you can also start Ovra with a folder or a file, as
with other editors: `ovra ~/code/app` in a terminal (Settings > General >
**Command line** installs the `ovra` command), or on a Mac a folder
dropped on the Dock icon. A file opens its project and then the file.

Links open Ovra too, from Slack, a browser or a pull request:
`ovra://task/<id>` (a task's More > **Copy link**) opens that task,
`ovra://project/<id>` a project Ovra knows, and
`ovra://clone?url=https://github.com/owner/repo` fills in the clone form,
where you press **Clone**. A link only opens and shows: it never starts an
agent or answers one. Links name tasks on the computer they were copied on.

A project can bring its own agent settings (its `.claude/` folder,
templates in `.ovra/agents/`, tool servers in `.mcp.json`). Until you trust them, agents run without
them. For a folder you did not write yourself, leave it untrusted.
A project you clone starts at **Ask first** (with a working sandbox,
**Work alone**) instead of Auto; pick Auto for it once you trust its code.

## 3. Tell the Coordinator what you want

The app opens on the Coordinator's conversation. Type what you want in
**Tell the Coordinator what to do**, the way you would say it to a
colleague:

> Fix the typo in the README

Press Cmd+Enter (Ctrl+Enter). From anywhere in the app, Cmd+N (Ctrl+N)
opens a small box to tell the Coordinator something without leaving what
you look at. Type **@** to point at a file, **#** to point at another
task (the agent gets its state, last report and changed files), **/** for
commands and templates. Up in an empty box brings back your earlier
messages of that conversation. Paste a long message from someone else (a Slack or Teams
message, a few lines or more) and it goes in as one quote pill, named by
who wrote it; the agent reads it as their words, not as your instructions.
Hover the pill to read it, press it to change it or make it your own text. In the desktop app the camera beside **+** adds a screenshot of a part of
the screen you pick (macOS; Linux with `grim` and `slurp` or
`gnome-screenshot`). The eye by the box lets the agent see what you have open: the
side panel's tab, the file, the lines on screen and what you selected. It
stays on until you press it again, and each message says only what changed.
Start with **!** to run a shell command yourself, such as `! git status`
(the box turns into a command line marked **shell**; Backspace in an empty
one goes back to a message):
it runs in the project's folder (in a task's box, in the task's folder),
its output shows in the conversation, and the agent gets it with your next
message. Up brings back earlier commands.

The Coordinator answers quick questions itself. When the project's access is
Auto or above, it also does small work itself, in your folder, the way your
own Claude Code does: a file, a command, a web search. For bigger work it
starts a task:
the task shows up in the list, and the conversation says it started. A
bigger task is split among **agents** that work at the same time, each in its
own copy of the project. [How a task runs](task-modes.md) has the details.

A task or Coordinator that answered while you were elsewhere has a dot on its
icon in the list; its tooltip says how many replies. Opening it, a **New** line
marks where the replies you have not read begin. When a task it started ends,
the Coordinator says in a sentence or two what came of it. After a break of
ten minutes or more away from the window, its conversation lists **While you
were away** where you left: each task that finished, failed or became ready
during the break once, with its state and a failure's reason; the
Coordinator's own words about them follow.

## 4. Answer what it asks

Agents never ask you directly: they ask the Coordinator, which answers what
it can. When something truly needs you, the task moves to **Needs you** at
the top of the list and the title bar counts it. **Next** (Cmd+J, Ctrl+J;
Alt+J in a browser) takes you to the next thing that waits.

A request shows what the agent wants to do, the exact command or file, and
why it matters:

- **Allow once** lets this step run. **Deny** refuses it; **Deny and
  explain…** also tells the agent why, so it can try another way.
- **Always allow** lets exactly this command run without asking from now
  on, in this project.
- When the step needs one of Ovra's switches, **Turn on for this project**
  answers it for good, and **Run once** only now.

How often agents ask depends on the project's access level; see
[Access levels and the sandbox](safety.md).

**Stop** stops the current step; you can then write a follow-up.

Point at a message to see when it came, under it, and its actions in a
small bar over its corner. **React** (on an answer; a long press on the
phone) puts an emoji under it, and the agent hears of it with your next message.
A 👍 or ✅ on the latest answer is a yes: the agent goes on with what it
suggested. Agents react too: 👀 under your message means it took it on.

**Edit** on your own message, in a task or to the Coordinator, changes its
words in place (Enter saves, Esc keeps them; a long press on the phone). The
agent gets the new words at once, or with your next message if it is busy or
stopped, and answers what they change. On an earlier message, **Send from
here** instead goes back to before it (as Go back to here does) and sends
the new words from there.

A file named in the conversation opens when you click it. With the side
panel open it shows there; with the side panel closed it shows over the
conversation, read-only: Space or Esc closes it, **Open beside** moves it
into the side panel; a video file plays there, and a PDF shows its pages. Pictures and videos the agent looked at open there
too, whichever panel is open; a video plays in place, and ← and → go
through all of them in the conversation's order.

## 5. Keep the result

When the work is done, the task's conversation ends with **Ready to look
at**: the before and after pictures small, and what came of it in one line.
**Look** opens the work over the window: Summary (what it did, what it
checked, the pictures large) and Changes (the diff), with one bar:

- **Keep** brings the changes into your folder. For a big change, Keep
  waits until you press **Show changes** and read them.
- **Ask for changes** sends the agent back with your note.
- **Discard** drops the changes.

‹ and › in the Look window go to the next task to look at, and Keep moves
on by itself. An eye on a task in the list, and **To look at** in Needs you,
say what still waits; **Look at all** walks them in turn.

By default Ovra keeps a finished agent's work by itself when nothing about it needs
you (its check passed, no protected files, no clash); Undo takes it back.
Settings > Agents > **Keep changes** switches to keeping each one yourself.
[Keep, Discard and Undo](keep-and-undo.md) says what each choice does to
your files.

When a task you asked for is done, the Coordinator says in your language
what you got and where it is, with links to the files, and offers up to
three next steps as buttons. A button sends that step as your own message.

The three buttons at the right of the title bar show or hide the task
list, the conversation and the side panel (Cmd+B, Shift+Cmd+C and
Option+Cmd+B on a Mac; Ctrl+B, Shift+Ctrl+C and Alt+Ctrl+B elsewhere).
Ovra remembers what you hid.
With the conversation hidden, pressing a task in the list opens its
conversation in a panel beside that task; drag its corner to resize it.
Dragging the list's edge narrow folds it to the rail and the tasks' icons.

To go back to where you were (the Coordinator, a task, a tab of the side),
swipe right with two fingers on a trackpad, press your mouse's back button,
or press Cmd+[ (Ctrl+[). Swipe left, the forward button or Cmd+] (Ctrl+])
goes forward again. Over an open file they walk the places in your files.

## When something goes wrong

- **No sandbox** in a task's header means its commands run as you, without
  Ovra's sandbox. [Access levels and the sandbox](safety.md) says where the
  sandbox works and how to turn it on.
- **Queued**: as many agents run at once as your computer fits, all
  projects together; the rest start by themselves as places free.
  Settings > Computer sets how many agents, builds and simulators run at
  once. A build or a simulator boot past them waits its turn the same way.
- **Low memory** in the title bar: memory has been low for a minute.
  New agents, builds and simulators wait until it is back; the word opens
  what takes the memory and Turn off idle simulators.
- **Waits for your plan**: your Claude plan's usage limit was reached. The
  task goes on by itself when it resets.
- **Tries again soon**: the service was busy; Ovra tries the step again by
  itself.
