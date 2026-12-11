# Project rail

Status: the owner took the design canvas "Ovra: left panel readability"
into work on 2026-12-11 ("take it into work"): artboards C, C2 and R1 to
R10 with their notes are the source. It replaces the list's project blocks
of `several-projects.md` (A) and the group blocks of `project-groups.md`;
their other rules (one Coordinator per project, groups only unite
projects, read only, Home over all) stand.

## Why

With five or more projects open the list was a stack of cards in cards:
every project a block with a mark, a head, a folder line and a fold, a
group head that looked like a project, and a number on everything. The
person could not see at a glance where something waited for them.

## What it is

1. **Two columns.** The project rail (`ui/src/list/rail/`) on the left, the
   panel of tasks beside it. The list's width counts both; folded narrow
   (R8) the rail stays and the panel shows its glyphs only.
2. **The rail.** Home on top with its caption, a line, then the open
   projects in their order, each its mark (32 px). A group is its name on a
   grey plate over its projects' marks: a word, never a square, so it never
   reads as a project (R2). Under them a "+N" tile, then "+" (Open a
   folder…, New group…).
3. **Marks say only what needs the person** (R5, R10): a count of the
   distinct tasks and proposals that wait for the person (warm), a dot when
   a result is ready to review and nothing waits, nothing for work going
   on. A group's word sums its projects. Both are said in the button's name
   and tooltip ("ios, 1 needs you").
4. **Quiet projects** (`quiet.ts`, one rule: nothing works, waits, is
   unread, drafted or kept uncommitted) leave the rail for "+N", unless the
   window shows them. "+N" opens a list by name with its search field
   focused; projects the core knows that are not open follow under "Not
   open". No sort: a quiet project comes back by itself when work starts.
5. **The panel** shows what the rail picked (`scope.svelte.ts`, kept in the
   page's storage): a project (its name, a "<group> ›" link when grouped,
   the filter, More; its Coordinator row first, then its tasks, what waits
   first and warm, no heading), a group ("Group · N projects", its
   Coordinator first, then each project's tasks under its mark and name) or
   Home (what waits in every project, what is ready, one line about work).
   A row of Home opens its task in its project and the panel follows.
6. **Branches.** A task's agents hang on curved branches in their state's
   colour (warm waits, red failed, accent working or ready, grey done,
   dashed queued). An agent working in another project shows that
   project's mark and ↗ ("in <project>" for screen readers); in its own
   project its task has a "from <project> · <task>" line that opens the
   lead. A branch node takes its glyph from the agent's word, so a new word
   (such as a pull request's state) is one more word, not a new slot.
7. **Done.** One "Done · N" block at the panel's foot: the last day's
   finished tasks of what the panel shows; open, it lists them and
   "Older", which opens Earlier tasks in the centre. No per-project "N
   done" rows and no Archive in the panel.
8. **Filter** (R4): the magnifier, or Mod+F while the focus is in the
   list. Words mark the matches; chips Needs you, Working, Ready; All
   projects looks in every open project. Esc clears.
9. **Keys** (R6): Left from the panel to the rail, Right back; Up, Down,
   Home and End along the rail. Mod+1…9 (Mod+Alt in a browser tab) opens
   the Nth project on the rail.
10. **Shapes as well as colour** (R10): each state keeps its own glyph
    (`kit/StatusGlyph.svelte`); needs you is now a warm diamond, so no two
    states differ by colour alone.

## Left as it was, on purpose

- Queued stays a clock (owner, 2026-12-09: a dashed ring read as a frozen
  loader); Stopped stays a square.
- Mod+P stays Go to file; "+N" and Switch project find a project.
- Drag in the rail moves projects into and out of groups and reorders them,
  with the press-and-hold drag (`kit/press-drag.ts`) the list used.

## Dropped from the list

Project blocks and their fold, the quiet one-line project, the folder
line, the "Needs you" heading, per-block "N done", the foot's "Open a
folder…", "New group…" and "Earlier tasks" (now "+" and Older), the
project-coloured card tint and its contrast check, Mod+1…9 for rows, the
row's project chip for tasks started elsewhere (now the branch and the
from line), and project sort (dev 182b380, reverted).

## Tests

`ui/src/list/rail.svelte.test.ts`, `marks.test.ts`, `home-rows.test.ts`,
`filter.test.ts`; e2e `tests/e2e/specs/project-rail.spec.ts` (axe on each
panel), `shell.spec.ts`, `list-select.spec.ts`.
