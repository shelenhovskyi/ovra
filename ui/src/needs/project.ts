// A window shows one project's tasks. Something that waits in another
// project (its toast, its Needs you row, Next) opens that project first, so a
// task never shows inside a window of a project it does not belong to.

import { tick } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { ProjectId, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";
import type { Need } from "./queue";

/** The project `need` belongs to; null while its session is not known. */
export function projectOfNeed(transport: Transport, need: Need): ProjectId | null {
  if (need.what === "tool") return need.request.project;
  return agentSessions(transport).byId.get(need.session)?.project ?? null;
}

/**
 * Opens `project` in the window when another one is open, and waits until the
 * window has settled on it (it opens on the Coordinator), so what opens next
 * stays open.
 */
export async function intoProject(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  project: ProjectId | null,
): Promise<void> {
  if (project === null || !workspace.project || workspace.project.id === project) return;
  const opened = (await transport.call({ method: "projects.open", params: { id: project } })).data;
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = opened;
  await tick();
}

/** `intoProject` for the project of `session`. */
export function intoProjectOf(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  session: SessionId,
): Promise<void> {
  return intoProject(transport, workspace, agentSessions(transport).byId.get(session)?.project ?? null);
}
