# Groups of projects and Home

When several projects belong together (an app, its backend, a shared
library), put them in a **group**. A group only unites them in the list:
each project keeps its own Coordinator and its own tasks. On the project
rail a group is its name on a grey plate over its projects' marks.

## Making a group

- **Open a folder** that holds two or more git repositories: Ovra opens
  each as a project and puts them in a group named after the folder.
- When two or more open projects sit in the same folder, the list offers
  to **Group** them. **Not now** stops the offer for that folder.
- **New group…** in the **+** menu at the rail's foot makes an empty one to
  drag projects into.

Drag a project's mark onto a group to put it in, onto the strip that shows
under the rail to take it out, or before another project to change the
order. Double-click a
name (or press F2, or use ⋯ > Rename) to rename a project or a group.
**Ungroup** in the group's ⋯ menu leaves its projects as they were, with
their tasks; Undo brings the group back.

## The group's Coordinator

Press the group's name on the rail: the panel shows the group's
Coordinator first, then each project's tasks under its name. The group's
Coordinator reads every project of the group and answers questions about them together ("which endpoint
does the app call?"). It has no tasks of its own: when you ask for work, it
splits the ask and hands each part to that project's Coordinator, which
shows it as **From the <group> Coordinator** and runs it at the level you
chose. Each project's own Coordinator also knows its group and the other
projects in it.

## Home

**Home** tops the rail: the same kind of Coordinator, over all your
projects. Its panel lists what waits for you in every project, and a press
opens it in its project. Projects that share a name go by the repository
they sit in (`tgym / ios`).

Home also reads the web, and makes skills for your own Claude, the ones
every project loads: ask it for one and it shows the whole skill with a
**Save** button, which saves it in your Claude folder (never over a skill
already there). Under Home's box you pick how hard it thinks and, with
several Claude accounts, which one answers and gets the skill. A group's
Coordinator does not read the web, so its projects' code stays inside the
group.

## The wall between groups

Agents of a group read the projects of another group, or the projects
outside any group, as any folder outside their own, but a change there
asks you on a card, at every access level, Bypass included. **Always
allow** on that card lets agents of this project change that one project
without asking from then on (it is the folder's **Read and write** in
Settings > Access > Folders). Home reads only the projects outside groups:
it knows a group's projects by their names and tasks and passes questions
about their files to them. When a task asks to start work in a project on
another side, you always see the card with the exact text that goes over.

To let two projects change each other without asking, put them in one
group.

## Read only

A project of a group can be set to **Read only** in its ⋯ menu, for
example a backend that agents of the app should read but never change. Its
name turns quiet with a small eye. No task or agent starts in it, no task
gets a copy of it, Ovra keeps nothing into it, and at every access level,
Bypass included, agents' file tools may not write there. Your own edits,
Keep and push stay yours.

Without a sandbox, a shell command an agent runs elsewhere could still
write there; turn the sandbox on (Settings > Access) to hold that too.
