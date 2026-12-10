# Task after task

> Amended by ADR 0042 (one task graph, run by a scheduler, and a living spec
> per task).

Status: building 2026-12-02. The owner approved it with the forgotten
features list (item 3, "Next task on top of this").

## Problem

A person reads a task's changes and already knows the next step ("now add
tests for it", "now use it in the settings page"). Today they must keep the
first task, then start the second one. While the first waits for review the
second cannot start, or starts from the project without the first one's
changes.

## Design

1. **Where.** A one-agent task in its own copy that has changes waiting for
   Keep or Discard offers "Next task on top of this…" in its More menu. A
   small sheet takes the prompt and a choice:
   - **Start now on top of it** (`on_top`): the new task's copy starts from
     a snapshot of the first task's copy as it is now, so it sees those
     changes. Its review shows only its own changes.
   - **Start after Keep** (`after_keep`): the new task waits; once the
     first task's changes are kept it starts from the project, which then
     holds them.
2. **Core.** `orchestration.start` with `solo` takes
   `after: {task, start}`. The first task must be a solo task of the same
   project whose worker's copy still exists (for `on_top`), not an
   attempt and not waiting on a task itself; several tasks may follow
   one. No
   `repos` or `attempt_of` with it. `Task.after` says which task it
   follows, and `Task.after_state` where that stands:
   - `waits`: `after_keep`, the first task is not kept yet. Its worker is
     `queued`, without a copy; it does not take a place and starts only
     once the first task is kept (then as any queued worker, within the
     agent limit). Its copy is made then, from a fresh snapshot of the
     project.
   - `keep_first`: `on_top`, the first task is not kept yet. Its Keep is
     refused ("Keep the first task first"): keeping it alone would bring
     its own changes without the ones they build on.
   - `discarded`: the first task's changes were discarded, or its copy
     went away with nothing to decide (it ended without changes). The
     person chooses with `orchestration.unlink`.
   - `None`: the first task was kept; the link is only history.
     The state is worked out from the first task's newest review item each
     time, so an Undo keep or a reopened review moves it back.
3. **Unlink.** `orchestration.unlink {task, drop}`: `drop` stops the task
   and discards its open changes. Without `drop`, a waiting task starts
   from the project now (no longer after Keep); an `on_top` task starts
   again as a new task with the same first prompt from the project, and
   the old one is dropped once the new one started. Answers the task that
   goes on (or the dropped one). A waiting task's first message does not
   outlive Ovra: after a restart its session is stopped, so once the first
   task is kept (or on unlink) it starts again as a new task with the
   prompt kept in its task record.
4. **Protected changes.** `on_top` is refused while the first task's open
   changes include protected files or git settings: the new agent would
   read them before the person did, and its own review would not show
   them. `after_keep` is fine, as the person decides on them first.
5. **UI.** In the list the new task sits right under the first task, a
   step in. While that is what holds it, its row says "Starts after Keep"
   (queued), "Keep the first task first" (its changes wait) or "The task
   it builds on was discarded" in place of its word; otherwise its own
   word shows. The line above a waiting task's dock offers to start from
   the project now, so a first task that is never decided holds nothing.
   A task on top is not offered that: it already has work of its own.
   When the first task's changes were discarded the task shows
   "The task it builds on was discarded." with "Start from the project"
   and "Drop". Drop acts at once with an Undo line (no confirmation); the
   drop is sent when the line goes.

## Not done

- Following a split task (with a Coordinator) or more than one task in a
  chain at once.
- Bringing later changes of the first task (after "Ask for changes") into
  an `on_top` task that already started.
- Warm copies (item 12) come after this, in their own spec.
