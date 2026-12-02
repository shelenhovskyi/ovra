// How other areas open a terminal in a folder (the file tree's "Open in
// terminal") or show one the core opened (a task's "Continue in terminal"):
// the terminal panel, once mounted, handles the request.

import type { ProjectId, TerminalId } from "../lib/protocol";

type Handler = (cwd: string) => void | Promise<void>;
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

/** Opens a new terminal tab in the open project, its shell starting in the project-relative folder `cwd`. */
export function openTerminalIn(cwd: string): void {
  void handler?.(cwd);
}

/** Called by the terminal panel; returns a function that stops handling. */
export function handleOpenTerminalIn(next: Handler): () => void {
  handler = next;
  return () => {
    if (handler === next) handler = null;
  };
}
