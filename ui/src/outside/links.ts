// `ovra://` links clicked outside the window (`app/src/links.rs`). A link
// only opens and shows: a task in its own project, a project Ovra knows, or
// the clone form filled in, where the person presses Clone. Nothing here
// starts an agent, answers a request or changes a file.

import { tick } from "svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { Project, SessionId, SessionInfo } from "../lib/protocol";
import type { OvraLink, Transport } from "../lib/transport";
import { showProject } from "../shell/open-projects.svelte";
import type { Workspace } from "../shell/workspace.svelte";

/** What the window shows for a link it cannot open by itself. */
export type LinkAsk = { kind: "clone"; url: string } | { kind: "missing"; what: "task" | "project" };

/** The link that opens `session`'s task, for "Copy link": session ids are letters, digits and `-_.:` already. */
export function taskLink(session: SessionId): string {
  return `ovra://task/${session}`;
}

/** `id`'s session wherever Ovra knows it: the loaded ones first, then each project's list. */
async function findSession(transport: Transport, id: SessionId): Promise<SessionInfo | null> {
  const known = agentSessions(transport).byId.get(id);
  if (known) return known;
  const projects = (await transport.call({ method: "projects.list" })).data;
  for (const project of projects) {
    const { data } = await transport.call({ method: "agents.list", params: { project: project.id } });
    const found = data.find((s) => s.id === id);
    if (found) return found;
  }
  return null;
}

/** Shows `project` in the window, unless it shows it already; `arrive` shows what opens there, with it. */
async function into(
  transport: Transport,
  workspace: Workspace,
  project: Project["id"],
  arrive?: () => void,
): Promise<void> {
  if (workspace.project?.id !== project) await showProject(transport, workspace, project, arrive);
  else arrive?.();
  await tick();
}

/** Opens what `link` names; answers what the window has to show instead, if anything. */
export async function openLink(transport: Transport, workspace: Workspace, link: OvraLink): Promise<LinkAsk | null> {
  switch (link.kind) {
    case "task": {
      const session = await findSession(transport, link.id).catch(() => null);
      if (!session) return { kind: "missing", what: "task" };
      // A part's link opens its task; the lead is known once its project's tasks are.
      const sessions = agentSessions(transport);
      await sessions.show(session.project).catch(() => {});
      await into(transport, workspace, session.project, () => workspace.openTask(sessions.leadOf(session.id)));
      return null;
    }
    case "project": {
      const projects = await transport
        .call({ method: "projects.list" })
        .then((r) => r.data)
        .catch(() => []);
      if (!projects.some((p) => p.id === link.id)) return { kind: "missing", what: "project" };
      await into(transport, workspace, link.id);
      return null;
    }
    case "clone":
      return { kind: "clone", url: link.url };
  }
}
