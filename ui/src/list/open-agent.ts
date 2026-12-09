// Opening a task or one of its agents from the list or a task's conversation
// (owner, 2026-12-08): a chat that is already on screen washes once to show
// where it is; an agent's row menu picks where agents open (beside their task
// or in the centre), kept for every plain press after it.

import { agentPrefs } from "../agents/prefs.svelte";
import type { SessionRole } from "../agents/sessions.svelte";
import { flash } from "../kit/flash";
import type { SessionId } from "../lib/protocol";
import type { Workspace } from "../shell/workspace.svelte";
import { sidePick } from "../side/pick.svelte";

type Roles = { roles: ReadonlyMap<SessionId, SessionRole> };

/**
 * The agent whose conversation the side shows beside its task, if any. The side's Parts tab is the open
 * task's, so the agent picked there counts only while its lead is in the centre: on the Coordinator or
 * another task the side shows something else, though it still remembers Parts and the pick.
 */
export function besideNow(workspace: Workspace, sessions: Roles): SessionId | null {
  const side = workspace.side;
  const part = sidePick.part;
  if (agentPrefs.agentsOpen !== "beside" || !side.open || side.tab !== "parts" || part === null) return null;
  const role = sessions.roles.get(part);
  return role?.kind === "worker" && role.coordinator === workspace.selected ? part : null;
}

/** The chat of `id` is on screen already: it washes, and true; else false and nothing happens. */
export function flashIfOpen(workspace: Workspace, sessions: Roles, id: SessionId): boolean {
  if (workspace.place.sheet === null && workspace.selected === id) {
    flash(document.querySelector("[data-testid=centre-place]"));
    return true;
  }
  if (besideNow(workspace, sessions) === id) {
    const chat = document.querySelector("[data-testid=part-chat]");
    flash(chat?.closest("[data-testid=side], [data-testid=side-over]") ?? chat);
    return true;
  }
  return false;
}

/** Opens a task's agent beside its task or in the centre, and keeps that as where agents open. */
export function openAgentIn(workspace: Workspace, sessions: Roles, id: SessionId, where: "beside" | "middle"): void {
  agentPrefs.agentsOpen = where;
  if (where === "middle") {
    workspace.openTask(id);
    return;
  }
  const role = sessions.roles.get(id);
  const lead = role?.kind === "worker" ? role.coordinator : null;
  if (!lead) return;
  sidePick.part = id;
  workspace.openTask(lead);
  workspace.setSide({ open: true, tab: "parts", scope: "task" });
}
