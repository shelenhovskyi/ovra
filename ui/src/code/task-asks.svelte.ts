// Staying in the task from the project's Code sheet (docs/specs/redesign-board.md,
// K3). While the Code sheet lies over a task, "Ask in this task" (the editor's
// menu) and "Mention in this task" (the tree's menu) hand a selection, a
// problem, a file or a folder to that task: it waits here until the task's
// composer takes it, and the sheet closes back to the task.

import type { ContextWhat, SessionId } from "../lib/protocol";

type Ask = { session: SessionId; what: ContextWhat };

class TaskAsks {
  /** Items handed to a task and not yet taken by its composer, oldest first. */
  waiting = $state<Ask[]>([]);
}

export const taskAsks = new TaskAsks();

/** Who takes an ask now: set while the Code sheet lies over a task. */
let into: ((what: ContextWhat) => void) | null = null;

/** Makes `handler` take asks until the returned function is called. */
export function askInto(handler: (what: ContextWhat) => void): () => void {
  into = handler;
  return () => {
    if (into === handler) into = null;
  };
}

/** Whether the Code sheet lies over a task, so menus offer to ask in it. */
export function overTask(): boolean {
  return into !== null;
}

/** Hands `what` to the task under the Code sheet; false when no task is under it. */
export function askInThisTask(what: ContextWhat): boolean {
  if (!into) return false;
  into(what);
  return true;
}

/** Puts `what` in `session`'s waiting asks. */
export function addAsk(session: SessionId, what: ContextWhat): void {
  taskAsks.waiting = [...taskAsks.waiting, { session, what }];
}

/** Takes `session`'s waiting asks out, for its composer to add as chips. */
export function takeAsks(session: SessionId): ContextWhat[] {
  const mine = taskAsks.waiting.filter((ask) => ask.session === session);
  if (mine.length > 0) taskAsks.waiting = taskAsks.waiting.filter((ask) => ask.session !== session);
  return mine.map((ask) => ask.what);
}
