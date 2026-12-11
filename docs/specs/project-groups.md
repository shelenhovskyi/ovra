# Groups of projects and Home

Status: the owner picked "Home and groups of projects" from the variants
page on 2026-12-09, shaped it ("a group only unites projects; each keeps
its own tasks"; rename, drag and drop, a folder with several repositories
becomes a group by itself, read only quieter) and said "implement" after
the clickable prototype (`home-coordinator-2026-12-09/prototype.html` in
the project's shared files). Where the prototype and this spec differ,
this spec wins. ADR 0038.

## Why

Each project has one Coordinator that sees only its folder. A product
made of several repositories (an app, a client library, a backend) has no
place where the person can say one thing about all of them, and no place
exists for "what is going on everywhere" or for an idea that has no
folder yet. Agents also need to read a backend they must not change.

## What it is

1. **A group** unites open projects in the list. Its head is a section
   heading, never a project's shape (owner, 2026-12-11): a chevron that
   folds it, its name in small grey words that open the group's
   Coordinator, no mark, no frame, no second line. Under it the projects'
   blocks as today, each with its own Coordinator and its own tasks. A group
   has no tasks of its own and there are no shared tasks across its
   projects. A folded group is its heading alone, with the most urgent
   state of its projects' tasks as one glyph and the number of projects. Groups are kept by the core (the phone shows them too).
2. **How a group comes about**, without the person setting anything up:
   - "Open a folder…" on a folder that is not itself a git repository and
     holds two or more git repositories directly inside opens each as a
     project and puts them in a group named after the folder.
   - When two or more open projects sit in the same parent folder and are
     in no group, the list offers once, in one line: "spark-ios, ios and
     backend are in one folder, spark. Group them?" with Group and Not now.
   - "New group…" in the list's foot makes an empty-named group from the
     open project and starts renaming it.
3. **Rename** a project or a group: double-click its name in the list, F2
   on its row, or ⋯ > Rename. Enter keeps, Escape drops. A project's name
   is Ovra's display name; the folder keeps its own.
4. **Drag and drop** in the list: a project into a group (onto its head or
   one of its projects), out of a group (onto the strip under the list,
   "Drop here to take it out of the group"), or before another project to
   change the order; a group moves as a whole. A group left with no
   project goes away. Ungroup (group ⋯) puts its projects back in place
   and keeps their tasks; Undo brings the group back.
   Dragging follows the pointer (`ui/src/kit/press-drag.ts`), not HTML
   drag and drop: in the app the web view hands every drag to the file-drop
   handler, so a page drop never comes (`scripts/check_drag.py`).
   **Order** (owner, 2026-12-11): "Sort projects…" in a project's or
   group's ⋯ picks Manually (drag to reorder, the default), By recent
   activity (newest status change or start of a project's tasks; a group
   by its newest project; held while the pointer or keyboard is in the
   list) or By name. It orders the list's blocks only; a group keeps its
   projects' order. A drag under a sort takes the shown order as the
   manual one. Kept per window in the page's storage.
5. **Read only.** A project in a group can be set to Read only (group
   Projects menu, or the project's ⋯). Its row shows only a quiet eye
   beside a muted name; the tooltip says "Read only: agents only read it".
   - Ovra keeps it fresh: it fetches and keeps a clean copy of the default
     branch for agents to read. The person's own folder is untouched.
   - Agents of the group read it; at every level, Bypass included, nothing
     writes to it, commits, merges or pushes it, and no task starts in it,
     gets a copy of it or is kept into it by Ovra. The person's own Keep,
     publish or push stay theirs. Limit: without a sandbox a shell command
     (or a link into it) can still write there; the file tools are refused.
     A terminal session reads the deny when it starts.
     It is refused while agents work in it or in a copy of it.
   - An ask to change it gets one card: "Start a task in backend" (only
     that task writes there), "Write it up for the backend team", or "Keep
     read only".
6. **The group's Coordinator** sees the group's projects (tasks, what
   waits for the person, notes, plans) and reads their files, read only
   ones included. It has no tasks: it splits an ask and hands each part to
   the project's Coordinator without a card, keeps their order ("waits for
   ios"), and gathers their reports. Its conversation shows each handed
   task as a line with the project's mark. It keeps its own notes and plan
   (a goal across the projects), in Ovra's data. It only reads; each task
   runs at its own project's level.
7. **A project's own Coordinator knows its group** (owner, 2026-12-09):
   its prompt names the group and the group's other projects (name,
   folder, read only or not), so it can say "backend has that endpoint"
   or pass work to a fellow project through `start_task` as today.
8. **Home** is one plain line with a house above all blocks (no frame;
   2026-12-11), shown once two or more projects
   are known. It sees every project and group and hands an ask to the
   group's or project's Coordinator. It can open a folder, and create a new
   project (git init in a new folder) after one Create. Its notes are
   about the person (language, habits); a fact about one project goes to
   that project's notes. It only reads.
9. **Phone**: the Coordinator tab lists Home, then groups with their
   projects under them, then projects outside groups; read only projects
   show the eye.

## Steps

- **G1.** Groups in the core (store, `projects.groups`, `group_*`,
  `rename`, `move` requests, `projects.changed` covers them) and in the
  list: group blocks, the offer, "New group…", the folder with several
  repositories, rename, drag and drop, Ungroup with Undo.
- **G2.** Read only projects: the switch, the fresh copy, refusals in the
  policy at every level, the card.
- **G3.** The group's Coordinator; each project's Coordinator told its group.
- **G4.** Home.
- **G5.** Phone; README, guide, landing page.

## The wall between groups (2026-12-10)

ADR 0038, amendment 2026-12-10: each group is one side, the loose
projects another. Since the amendment of 2026-12-11 reads cross it and a
change asks the person at every level unless a `WriteFolder` `auto` rule
lets it: the core's check (`agents/walls.rs`, paths, a command's text,
another server's input) and Claude's `Edit` ask rules
(`AgentSpec::walled`). Home reads loose
projects only; its facts mark a group's projects. `start_task` across the
wall always asks. Tests: `groups` (sides), `agents::walls` (changes found, rules that let them),
`a_group_s_coordinator_reads_its_projects_and_hands_asks_on` (Home and
group answers), `across_the_wall_between_groups_the_card_asks_whatever_the_rules`,
`at_bypass_a_change_past_the_wall_between_groups_asks_until_the_person_allows_it`,
launch (`walled_folders_become_claude_s_own_ask_rules`).

## Not in this

Shared tasks across a group's projects (ADR 0018 tasks stay as they are,
opt-in, and are not offered inside groups), a project in two groups,
groups inside groups, colours for groups.

## Tests

Store: groups survive a restart, a removed project leaves its group, an
empty group goes away, rename, order. Core: wire snapshots, refusals for
unknown ids and empty names. UI: the group block, the offer, the folder
with several repositories, rename keys, drop targets (unit tests on the
move logic), one e2e flow (open a folder with two repositories, see the
group, rename it, drag a project out). Read only: a policy test per level
that every write, commit, merge, push and task start is refused.
