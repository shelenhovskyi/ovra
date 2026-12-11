// The window's project is the project of what is open (several open projects
// are blocks in the list). Something that waits in another project (its toast,
// its Needs you row, Next, its row in the list) opens that project first, so a
// task never shows inside a window of a project it does not belong to.

import { tick } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { showProject } from "../shell/open-projects.svelte";
import type { Workspace } from "../shell/workspace.svelte";
import type { Need } from "./queue";

/** The project `need` belongs to; null while its session is not known. */
export function projectOfNeed(transport: Transport, need: Need): ProjectId | null {
  if (need.what === "tool") return need.request.project;
  return agentSessions(transport).byId.get(need.session)?.project ?? null;
}

/**
 * Opens `project` in the window when another one is open, and waits until the
 * window has settled on it; `arrive` shows what opens there, in the same step
 * as the project (`showProject`), and runs as well when no project changes.
 */
export async function intoProject(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  project: ProjectId | null,
  arrive?: () => void,
): Promise<void> {
  if (project === null || !workspace.project || workspace.project.id === project) {
    arrive?.();
    return;
  }
  await showProject(transport, workspace, project, arrive);
  await tick();
}

/**
 * `intoProject` that never fails, for something of a session the person
 * pressed (a row, a toast, a Needs you entry): it always opens. When its
 * project does not open, the window stays where it is and the thing opens
 * there; the answer says whether the window moved.
 */
export async function towardProject(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  project: ProjectId | null,
  arrive?: () => void,
): Promise<boolean> {
  try {
    await intoProject(transport, workspace, project, arrive);
    return true;
  } catch {
    arrive?.();
    return false;
  }
}

/** `towardProject` for the project of `session`. */
export function intoProjectOf(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  session: SessionId,
  arrive?: () => void,
): Promise<boolean> {
  return towardProject(transport, workspace, agentSessions(transport).byId.get(session)?.project ?? null, arrive);
}
