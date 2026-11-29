# Your first task in five minutes

This page takes you from an empty window to a change you have kept. It
assumes Ovra is running (see the [README](../../README.md#try-it)).

## 1. Install Claude Code and sign in

Ovra does not do the work itself. It runs Claude Code, the `claude` command
line program, on your computer, with your own Claude account. Ovra never
sees your password or your sign-in.

If `claude` is not installed, Ovra shows a card with "Claude is not
installed" and the install command for your system, with a Copy button.
Paste it in a terminal, then run `claude` once and sign in. Ovra checks
again by itself; the card goes away when Claude is ready.

Signing in to the Claude desktop app or claude.ai does not sign in the
`claude` program. Sign in from the terminal.

## 2. Open a project

On the start screen, press **Choose folder…** (Ctrl+O, or Cmd+O on a Mac)
and pick the folder with your code. **New project…** makes a new folder
for you instead.

The project opens in **Tasks**, the home of Ovra. Use the **Tasks | Code**
switch at the top (Ctrl+E or Cmd+E) to see the files, editor, git and
terminal; switch back to Tasks to work with Claude.

A project can bring its own Claude settings (in its `.claude/` folder).
Until you trust them, Claude runs without them, and a line under the task
says "Project settings: not trusted". Press **Review** there to see them
and decide. For a folder you did not write yourself, leave it untrusted.

## 3. Write the task

Type what you want in the field that says **What should Claude do?** Say
it the way you would say it to a colleague, for example:

> Fix the typo in the README

Under the field, the button **In this folder** is the mode. Leave it for
your first task; [Ways to run a task](task-modes.md) explains the others.
Press **Start**, or Ctrl+Enter (Cmd+Enter).

To point Claude at a file, press **@** and pick it.

## 4. Answer Claude's questions

The task shows up in the list on the left, under **Working**. In the
middle you see what Claude does, one line per step.

When Claude wants to change a file or run a command, it stops and asks.
The task moves to **Needs you**, the title bar says "1 needs you", and a
card shows what Claude wants to do:

- **Allow** lets this one step run.
- **Deny** refuses it. **Deny and explain…** refuses and tells Claude why,
  so it can try another way.
- **Details** shows the exact command or the change to the file.

Read the card before you press Allow. A command runs on your computer, and
Discard cannot take back what a command did. If you want Claude to ask
less often, see [Safety](safety.md).

**Stop** stops the current step; you can then write a follow-up. **End
task** ends the whole task.

## 5. Keep the result

When Claude is done, the task moves to **Ready for review** and shows a
short summary (Done, Checked, Left) and the files it changed. Open each
file to see its diff; **Keep changes** waits until you have looked at
every file. Then choose:

- **Keep changes**: you accept them.
- **Discard…**: the changes go away (Ovra asks once more first).
- **Ask for changes**: tell Claude what to do differently; it works on
  the same task again.

After Keep, Ovra offers what comes next: a **New task**, or **Write
tests** for the files you kept. [Keep, Discard and Undo](keep-and-undo.md)
says what each choice does to your files, and how to undo a Keep.

All tasks that wait for a decision are also in **Reviews**, the tray icon
at the top right (Ctrl+Shift+R, or Cmd+Shift+R).

In a browser (headless mode) a few shortcuts change so they do not clash
with the browser's own: Reviews is Alt+Shift+R there. **Search or run** at
the top (Ctrl+K) lists every command with its shortcut.

## When something goes wrong

- **"No sandbox: the agent can change anything you can"** under the task
  means Claude runs without Ovra's sandbox on this computer. It still asks
  before each change. [Safety](safety.md) says where the sandbox works.
- **Waiting, 1st in line**: up to 3 tasks run at once and the others wait
  their turn. Change the number in Settings (Ctrl+, or Cmd+,) under Agents.
- **Signed out** next to Claude under the task field: run `claude` in a
  terminal and sign in again.
