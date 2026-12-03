// The small views as sheets (docs/specs/redesign-board.md, S5): the
// Activity log, Skills and tools, Servers and This week. The palette opens and closes
// them with the ids and keys they had as main-area views; inside a sheet the
// views drop their own header and Escape (`inSheet`), as the sheet has both.

import { getContext, setContext } from "svelte";
import { registerCommand } from "../keys/commands";
import type { SheetTarget, Workspace } from "../shell/workspace.svelte";

export type ViewName = Extract<SheetTarget, { kind: "view" }>["name"];

export const VIEW_SHEETS: Record<ViewName, { title: string; command: string; keys?: string; keywords: string[] }> = {
  audit: { title: "Activity log", command: "audit.toggle", keys: "Alt+Mod+L", keywords: ["audit", "history"] },
  catalog: {
    title: "Skills and tools",
    command: "catalog.toggle",
    keywords: ["skills", "subagents", "slash commands", "hooks", "mcp", "tools", "rules", "claude.md", "agents.md"],
  },
  servers: { title: "Servers", command: "servers.toggle", keys: "Alt+Mod+S", keywords: ["dev servers"] },
  week: {
    title: "This week",
    command: "stats.week",
    keywords: ["stats", "month", "commits", "streak", "heatmap", "kept", "discarded"],
  },
};

/** Opens view `name` in the sheet, or closes it when it is what the sheet shows. */
function toggleView(workspace: Workspace, name: ViewName): void {
  const sheet = workspace.place.sheet;
  if (sheet?.kind === "view" && sheet.name === name) workspace.closeSheet();
  else workspace.openSheet({ kind: "view", name });
}

/** Registers the palette's commands of the view sheets; returns the way to remove them. */
export function registerViewSheets(workspace: Workspace): () => void {
  const off = Object.entries(VIEW_SHEETS).map(([name, view]) =>
    registerCommand({
      id: view.command,
      title: view.title,
      category: "View",
      keys: view.keys,
      keywords: view.keywords,
      run: () => toggleView(workspace, name as ViewName),
    }),
  );
  return () => {
    for (const unregister of off) unregister();
  };
}

const IN_SHEET = Symbol("in-sheet");

/** Tells the views below that a sheet frames them. */
export function provideInSheet(): void {
  setContext(IN_SHEET, true);
}

/** Whether a sheet frames this view: its title and Escape are the sheet's then. */
export function inSheet(): boolean {
  return getContext<boolean | undefined>(IN_SHEET) === true;
}
