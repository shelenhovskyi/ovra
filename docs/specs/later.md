# Later: tasks kept for later

Status: building 2026-12-09. The owner picked variant A of the backlog
page (2026-12-09 22:12 UTC). ADR 0039.

## Problem

Ideas for later get lost. A task's summary says what it left out ("Left:
tests for the share sheet"); the Coordinator proposes a task and the person
says "Not now"; the person thinks of something while every agent is busy.
None of it is kept anywhere they can start it from later. Queued tasks,
"Next task on top of this" and schedules all start work; nothing keeps an
idea that is not started.

## Design

1. **What.** Each project keeps a list of things to do later: a title (at
   most 120 characters), an optional note (at most 2,000) and where it came
   from: the person, the Coordinator, or a task (by id). The order is the
   person's: new ones go last, they drag to reorder. Kept by the core with
   the project's Coordinator conversation (`orchestration` state), not in
   the repository. At most 200 per project.
2. **Where it shows.** A fold "Later · N" in the project's block in the
   task list, under its tasks and above "N done", folded until the person
   opens it (kept per project, as "N done"). No items, no fold. A row: a
   dashed square, the title, and in grey where it came from ("you" is left
   out: what differs from the default). The pointer on a row shows Start.
   A press opens the row's own menu: Start, Edit…, Drop (with Undo, no
   confirmation). A quiet block line ends with "N later" beside "N done".
3. **How things get in.**
   - The person: a Later button beside Start in the Coordinator's box and
     the Cmd+N quick box (the first line is the title, the rest the note);
     "Not now" on a task the Coordinator proposed keeps that line in Later.
   - The Coordinator: a `LATER: <title>` line in its answer, with an
     optional ` -- <note>` after the title (at most three an answer;
     stripped, never streamed). It keeps one when the person says "not
     now", "later", "add to the backlog", or when a task's report names
     work it left out that the person may want. Each makes a quiet line in
     the conversation, "Added to Later: <title>", with Undo.
   - A task's lead: an Ovra tool `later` (title, note) for work it chose not
     to do. At most 10 from one task and 30 from agents waiting in a
     project; past that the tool says why. Text only: an item grants
     nothing, and starting it is the person's step.
4. **How things get started.** Only by the person: Start on the row, or
   asking the Coordinator ("take the tests from Later"). Start writes the
   title as the person's line in the Coordinator conversation and starts a
   task for it as the Coordinator would, at the project's level (from a
   phone, below Bypass as `coordinator.start`). An item the person wrote
   gives its note as their words; an agent's note goes to the lead as
   data, as a Coordinator brief does. The item leaves Later; its task
   shows in the list as any other.
   The Coordinator sees the items as facts (`L<id>: title`, newest 20, only
   when there are some) and writes `TAKE L<id>` to start one when the
   person asks it to; it says so when a new ask is already in Later.
5. **A task set aside** (ideas list 2026-12-09, item 7): a task's More menu
   "Later" stops it and keeps it in Later with its copy (`task` on the
   item); Start goes on with that task instead of starting a new one. Built
   with the ideas thread, on this store.
6. **Phone.** The fold shows in the project's tasks with Start and Drop.
7. **Take them by themselves** (off): Settings > Agents "Start Later items
   when agents are free". On, when nothing in the project works or waits
   in the queue and an agent place is free, the first item starts as
   though the person pressed Start. Opt-in like schedules (ADR 0017).

## Protocol (`coordinator.*`)

- `coordinator.later {project}` answers `{items}`, in the person's order.
- `coordinator.later_add {project, title, note?}`: from the person.
- `coordinator.later_edit {project, id, title, note?}`.
- `coordinator.later_drop {project, id}`; `coordinator.later_undrop
  {project, item}` puts it back where it was.
- `coordinator.later_move {project, id, before?}`: before item `before`, or
  last.
- `coordinator.later_start {project, id}`: Start.
- Event `coordinator.later {project, items}` after every change.
- Said `later {items: [{id, title}]}`: the "Added to Later" line.

## Steps

1. Core store, protocol, Start, Not now, fake core; UI fold, row menu,
   Later in the boxes. Tests: core unit, UI component, one e2e.
2. Coordinator `LATER:` and `TAKE` lines, facts, the "Added to Later" line.
3. The lead's `later` tool (security code: reviewer).
4. Item 7 with the ideas thread; phone; the opt-in switch; README, guide.

## Not now

Priorities, labels, filters, imports from GitHub or Linear, a page of its
own (variants B and C). An "Older" fold for items untouched for 30 days
waits until a real list grows long.
