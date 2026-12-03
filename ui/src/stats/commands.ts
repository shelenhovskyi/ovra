// The palette's "Look back with an agent", and one look back per project
// that outlives the This week sheet: closing the sheet to open a file keeps
// what it found.

import { registerCommand } from "../keys/commands";
import type { ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Workspace } from "../shell/workspace.svelte";
import { LookBack } from "./look-back.svelte";

const looks = new Map<ProjectId, LookBack>();
/** Projects whose This week page should start a look back once it shows. */
const asked = new Set<ProjectId>();

/** `project`'s look back, made on first use. */
export function lookBackFor(transport: Transport, project: ProjectId): LookBack {
  let look = looks.get(project);
  if (!look) {
    look = new LookBack(transport, project);
    looks.set(project, look);
  }
  return look;
}

/** Whether the palette asked to look back at `project`; the ask is used up. */
export function takeLookBackAsk(project: ProjectId): boolean {
  return asked.delete(project);
}

/** Registers "Look back with an agent": opens This week, which starts it. */
export function registerStatsCommands(workspace: Workspace): () => void {
  return registerCommand({
    id: "stats.look_back",
    title: "Look back with an agent",
    category: "View",
    keywords: ["insights", "suggestions", "agents.md", "always allow", "rules", "week"],
    run: () => {
      const project = workspace.project;
      if (!project) return;
      asked.add(project.id);
      workspace.openSheet({ kind: "view", name: "week" });
    },
  });
}
