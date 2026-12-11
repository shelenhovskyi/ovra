# Several projects in one window

Status: the owner picked variant A on 2026-12-04 ("variant A is the best"),
asked for a second pass, then said "fix the cut rings and take it into work"
(09:12 UTC). Reference prototype: `multi-project/index.html` in the
project's shared files (variants of the first round: `variants.html`).
Where the prototype and this spec differ, this spec wins.

Amended 2026-12-11 by `project-rail.md`: the list's project blocks and group
blocks gave way to the project rail; what this spec says of them is history.

## Why

Today one window shows one project. A person with work going in three
projects jumps between them through the project menu in the top bar, and
does not see what waits in the others until they open the menu.

## What A is

1. **The list holds every open project as a block.** One block per open
   project, then the foot ("Open a folder…", Earlier tasks). Each project
   keeps its own Coordinator (owner, 2026-12-04: "Coordinators must be
   separate"): a block's head is its Coordinator (owner picked variant 3 of
   the head on 2026-12-04). With one project open there are no blocks and
   the Coordinator row is pinned on top, as before.
2. **A block** has a head that opens the project's Coordinator: the
   project's mark (two letters in the project's own colour, or its icon),
   its name cut with "…" when long, and under it the name of the folder it
   sits in (owner, 2026-12-07; the whole path in the tooltip), left out
   inside a group, whose heading already names it. No Coordinator icon on the
   mark (owner, 2026-12-11): every head opens its Coordinator and the tooltip
   says so. Unread replies are a dot on the mark, their count in the
   tooltip (owner, 2026-12-08). Beside
   it a ⋯ menu with Fold or Unfold and Close project, and a chevron that
   alone folds the block; the chevron shows under the pointer or focus only
   (2026-12-11), so a head does not read as a link. Under the head, the project's tasks as rows,
   exactly as the list draws them today (Needs you first, stable order,
   same row, same menu, same motion).
3. **A folded block** is its head alone, with one glyph for the most urgent
   state of its tasks (needs you, ready for review, working). No count, no
   word; the glyph's tooltip says it. Blocks fold only when the person folds
   them; the fold is remembered per project.

   **A quiet block** (owner, 2026-12-08, variant A): a project where no task
   works or waits, the Coordinator neither works nor says anything new (in
   every open project, not only the window's: 2026-12-10), finished tasks are
   folded and no kept changes wait for a commit is one line in its place: the small mark in grey and faint
   (its colour comes back under the pointer and while its Coordinator is open;
   owner, 2026-12-11), the name in grey, no frame,
   no folder line, no chevron; "N done" at its end opens its finished tasks.
   It grows back into its card as soon as work appears or something waits, and
   shrinks to a line again once it is quiet: the block's height eases between
   the two over `--dur-3`, the frame fades, the second line folds away (no
   motion under reduced motion). One rule decides it (`ui/src/list/quiet.ts`,
   2026-12-11), over the window's single sources: the project's entries in
   the Needs you list and its Coordinator's proposals, the core's unread
   count of its Coordinator (every project's, marked by the dot on its mark),
   and the rule for "at work" checked against `docs/specs/flow-state.cases.json`.
4. **Blocks keep their order**: the order the projects were opened in. They
   never move because one needs the person; the glyph says that.
5. **The window's project is the project of what is open.** Opening a task in
   another block makes that project the window's project (top bar name and
   branch, Files, Terminal, Search, Git all follow), with the task open,
   not the Coordinator. Opening a block's Coordinator makes its project the
   window's too.
6. **Open projects.** A project joins the list when it is opened (Open a
   folder…, the project menu, the start screen, a reload restores the
   list). Close project in a block's ⋯ menu takes it out of the list; when
   it was the window's project, the next block's project becomes it; the
   last one closed shows the start screen as today. The open projects are
   kept in the page's storage (`ovra.projects`), like the window's project.
7. **The project menu in the top bar stays** for now (recent projects not
   in the list, This week, machines); its "Close project" closes the
   window's project as in 6.

## Steps

Each step lands on `main` on its own, with tests.

- **S1. Blocks.** Points 1 to 7. With one project open the block has
  no head (the top bar names the project) and the list looks as before. The top bar's "Needs you" stays the
  window's project's (ADR 0022) until S2.
- **S2. Needs you across open projects.** The one count and its list cover
  every open project (they read every loaded project's sessions, and the
  blocks load each open project); a row of another project opens it as in 5
  (`needs/project.ts`). Rows in the Needs you menu carry the project's mark
  when more than one project is open.
- **S3. Parts in the side.** Part rows leave the list: a task is one row,
  and its glyph is the most urgent of its own state and its parts'. The
  side gets a **Parts** tab, first, for a task with parts: a row of part
  chips (the one that waits first; warm dot on the tab while one waits)
  and the chosen part's conversation with its own approvals and reply box.
  Changes, Files and Terminal then show the chosen part, and say whose.
  The lead's conversation does not repeat a part's approval; it says "N
  parts want approval" with a link that opens the Parts tab.
  _Changed 2026-12-09 (owner):_ the Parts (Agents) tab is gone. A part opens
  in the centre in place of its task, its header's chevron back to the task;
  the side keeps only tools (Changes, Files, Terminal, Preview, ...), since
  two conversations on screen are too many. The parts hang under their task
  in the list.
- **S4. Dropped** (owner, 2026-12-04): there is no Coordinator for all open
  projects. Each block's head is its Coordinator (points 1 and 2).

## Not in this

One Coordinator for several projects, several windows, a project in two windows, dragging blocks to reorder,
blocks folding on their own. Card tints and project icons came later: `project-icons.md`.

## Tests

Unit tests for the open-projects store (join, close, restore, storage
off), the mark (two letters, distinct for shop and spark-ios), the folded
glyph; a component test for the blocks; one e2e flow: two projects open,
open a task in the other block, the top bar follows, Close project.
