// How other areas open a terminal in a folder (the file tree's "Open in
// terminal", a `!` command's "Run again in Terminal") or show one the core
// opened (a task's "Continue in terminal"): the terminal panel, once
// mounted, handles the request.

import type { ProjectId, SessionId, TerminalId } from "../lib/protocol";

/**
 * A shell in a task's folder instead (its copy, or the project's), with a
 * command typed once it starts: run, or only typed for the person's Enter
 * (`type`, a run that was cut short: it could restart something half done).
 */
export type OpenIn = {
  task?: SessionId;
  run?: string;
  type?: string;
  /** With `task` and nothing to run: show the task's tab when one is open, named `title` when new (the side's Terminal of an agent's folder). */
  own?: { title: string };
};
type Handler = (cwd: string, more?: OpenIn) => void | Promise<void>;
/** True when it shows the terminal: the panel's project is `project`. */
type Shower = (id: TerminalId, title: string, project: ProjectId) => boolean;

let shower: Shower | null = null;

/** Shows the core's terminal `id` as a new tab of `project`; false while no panel of that project is there to show it. */
export function showTerminal(id: TerminalId, title: string, project: ProjectId): boolean {
  return shower?.(id, title, project) ?? false;
}

/** Called by the terminal panel; returns a function that stops handling. */
export function handleShowTerminal(next: Shower): () => void {
  shower = next;
  return () => {
    if (shower === next) shower = null;
  };
}

let handler: Handler | null = null;
/** A request made while no panel was mounted (the side was just opened): the panel takes it when it mounts. */
let pending: [string, OpenIn | undefined] | null = null;

/** Opens a new terminal tab in the open project, its shell starting in the project-relative folder `cwd`. */
export function openTerminalIn(cwd: string, more?: OpenIn): void {
  if (handler) void handler(cwd, more);
  else pending = [cwd, more];
}

/** True while a request waits for the panel: it then needs no empty first shell of its own. */
export function openWaiting(): boolean {
  return pending !== null;
}

/** Called by the terminal panel; returns a function that stops handling. */
export function handleOpenTerminalIn(next: Handler): () => void {
  handler = next;
  if (pending) {
    const [cwd, more] = pending;
    pending = null;
    void next(cwd, more);
  }
  return () => {
    if (handler === next) handler = null;
  };
}
