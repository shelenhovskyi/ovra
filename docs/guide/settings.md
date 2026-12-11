# Where each setting is

Settings opens with Cmd+, (Ctrl+, on Windows and Linux), from **Settings**
at the right of the top bar, or from the command palette. Its list has five
group pages; every other page sits under one of them, and the search field
at the top finds a page by its words ("sandbox", "phone", "theme"). Pages
marked _project_ belong to the project that is open and show only while
one is.

## General

How Ovra looks and tells you things.

- **Look**: Appearance (Light, Dark or the system's), Theme with **Edit…**
  and Window size.
- **Notifications and power**: System notifications, Play a sound when a
  task is done, Icon in the menu bar, Count on the Dock icon, **Open at
  login** and **Keep running when closed** (desktop app, both off: closing
  the window leaves Ovra in the menu bar, and a start at login waits there,
  so scheduled tasks run on time; turning Open at login on turns Keep running
  on too; off macOS Keep running also shows the menu-bar icon, the way
  back), **Open from anywhere** (a key that opens Ovra with the Coordinator's box), Keep
  computer awake, **Command line** (installs the `ovra` command that opens
  a folder or file from a terminal; desktop app on macOS and Linux).
- Links to the pages under it: Themes, Editor, Servers, Copies, Computer,
  Keyboard, Accessibility, About.

## Themes

Under General. Colours for light and dark, Corners, Spacing, Font, Code
font and Text size; **Import…** and **Export** a theme; **Fix** when some
colours are hard to read.

## Editor

Under General. Text size, Tab size, Indent with spaces, Wrap long lines,
Close brackets and quotes, Auto save (never over a file changed on disk),
Format on save.

## Servers

Under General, _project_. The commands that start your app (dev servers),
saved to `.ovra/servers.json`, which sandboxed agents can't change.
**Add server…** sets the command and its port; **Run in** picks the project
folder or each task's copy. The **Preview** tab of the side panel shows a
running server.

## Copies

Under General, _project_. **A new copy**: each task works in its own copy
of the last commit; what a copy runs before its agent starts
(`.worktreeinclude`, `.ovra/worktree.json`; steps new to the project, or
changed since you allowed them, wait for your **Allow and run** on the
task), **Keep a copy ready** (the
next task's copy is set up ahead) and **Task copies use** with **Clean
up**, which then lists each task whose copy stayed and why. **Copies left
behind** lists leftovers.

## Computer

Under General. How much of this computer agents may use, all projects
together: a **Level** or **Custom** numbers, **Wait when memory is short**,
**Fewer agents on battery** (off; when on, at most 2 agents at once on
battery and **Builds wait on battery**: new work waits for mains power,
running work goes on), and the simulators agents start or reuse (turn off
idle ones, clean grown ones).

## Keyboard

Under General. Every shortcut, by where it works. Shortcuts follow the key's
place, so they also work on other keyboard layouts.

To change a command's keys, point at its row, press **Change…** and then the
new keys (Esc cancels). Keys another command has are offered to swap. A
changed row has **Reset**; **Reset all** brings every default back. The
editing keys (Cmd or Ctrl with A, C, V, X, Z) and keys that only work in one
place, such as Y on an approval, stay as they are.

## Accessibility

Under General. Ovra follows the system's settings for contrast and motion.

## About

Under General. Which Ovra this is: version, mode and licenses. **Backups**
says when Ovra last copied its database (projects, tasks, conversations,
settings); it does so quietly once a day and keeps the last 7 copies in the
`backups` folder of its data folder, which the button beside it shows.
**Export all…** saves everything Ovra keeps (projects, tasks, conversations,
settings, themes and key bindings) as one `.ovra` file where you pick; keys,
task copies and project files stay out. **Import…** on another computer
makes a backup first, then adds the projects and settings that Ovra lacks
and changes nothing it has; tasks and conversations from the file do not
come in yet. Projects come in untrusted, and one whose folder is elsewhere
gets **Locate…**. In a browser, the export goes to the `exports` folder.

## Access

_Project_. What agents may do in this project without asking you.

- The project's level for new tasks: **Ask first**, **Auto** (the default)
  or **Bypass**; **Sandbox levels** fold in **Edit files** and **Work
  alone** where a sandbox works.
- **Sandbox**: on or off for this computer, and **Without a sandbox**,
  **Commands without a sandbox**.
- **Always asks, even at Auto** and **Never asks about** (answers you saved
  with **Always allow**; **Remove** takes one back).
- **Your environment**, **What leaves this computer** and **Activity log**.
- Links to the pages under it: Trust, Rules, Folders, Network, Keys.

A single task's level is on the access chip in its header, or More >
Access. See [Access levels and the sandbox](safety.md).

## Trust

Under Access, _project_. Whether agents load the project's own Claude
settings, hooks, rules, skills, templates and `.mcp.json` tool servers
(trusting turns those on). **Check and trust…** or
**Stop trusting**. Trust only projects you know.

## Rules

Under Access, _project_. Exceptions checked before the level: Deny first,
then Ask, then Auto; the first that matches decides. Each rule names a
Tool, an optional Match (or an Exact command) and an Action.

## Folders

Under Access, _project_. Folders outside the project agents may use
without asking, read only or read and write. Agents ask before each file
outside the project unless its folder is named here.

## Network

Under Access, _project_. **Allowed hosts**: the sites sandboxed agents and
their browser may reach; the rest is refused and logged. **Add host**.

## Keys

Under Access, _project_. Tokens agents use without seeing them (an npm or
deploy token, a simulator password), kept in the system keychain. For each
key, **When agents use** it: **Ask each task**, **Always allow** or
**Off**.

## Agents

Who does your tasks.

- Claude: whether it is ready and with which account, **Path to claude**
  and **Check again**; **Manage** your Claude accounts (**Add account**,
  **Make default**). New projects start with the default account; until
  you make one the default, the first account you pick for a project
  becomes it. Gemini CLI and Codex each have a card here too.
- **Model and effort** for new tasks (Auto, Auto at most, Always).
- **Keep changes**: **Automatically** or **After I review them**.
- **Archive finished tasks**.
- **Xcode tools**, and **Skills and tools** (**Open for this project**).
- Link to Setup check.

How many agents work at once, the plan, speed and your own agents are in
**Set up the Coordinator** (the Coordinator's More menu), not here. A
task's model, effort and account are in the run settings by its Start
button.

Skills for all your projects live in your own Claude folder
(`~/.claude/skills`); **Skills and tools** shows them under **Personal**.
Agents never write that folder themselves: ask any agent or the
Coordinator for such a skill, and its task shows a card with the skill's
text and **Apply**, which saves it.

## Setup check

Under Agents. What Ovra needs on this computer (claude, git, gh, the
sandbox), with what to fix and **Check again**.

## Extras

Everything here is off until you want it. Each one adds one thing where you
use it.

- **Starting tasks**: Plan first, Several attempts, Other repositories too,
  Scheduled tasks, Take the recommended answer after 30 minutes, Name
  tasks on this computer (where it has a model of its own, on by default),
  Research agents at once.
- **Reviewing and watching**: Resource usage, Context meter, Plan limits,
  What each session ran with, Frame rate, Web Inspector, Start in a
  terminal, Run tests from the editor.
- **Task templates**: saved tasks you start by typing `/` in a message box.
- Links to the pages under it: Schedules, Extensions.

## Schedules

Under Extras, _project_; shows once **Scheduled tasks** is on. Tasks that
start by themselves at set times, when a check fails on your pull requests,
or when an issue gets a label. **Add schedule…**, **Add morning
summary…**, **Run now**. They run only while Ovra runs: turn on **Open at
login** in General so a closed window or a restart does not miss them.

## Extensions

Under Extras. Formatters, linters, languages and screens for files, and
tools for agents, added from a folder with `ovra-extension.json`: **Add
from folder…**; each can be off in this project.

## Devices

Your phone, and other computers that run agents. Links to Phone and Remote
machines.

## Phone

Under Devices. **Let my phones connect over this Wi-Fi**, **Pair a phone**
(scan the code, check the four digits), **Paired phones** with **Forget**.
A phone answers requests, replies and stops tasks; it opens no files,
commands or settings.

## Remote machines

Under Devices. Run tasks on another Linux computer over SSH, with your own
SSH setup: **Add a machine**, install or restart Ovra there, trusted host
keys.
