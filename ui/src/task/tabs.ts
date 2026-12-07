// Which of the task sheet's tabs beyond Conversation, Review and Code a task
// has (docs/specs/redesign-board.md, T6): Preview while its browser shows a
// page, one of its dev servers runs or it made a web page of its own (pages.ts),
// Terminal while it runs in a terminal.
// Where the platform has no agent browser and no servers the tab is hidden,
// not shown dead.

import type { ServerInfo } from "../lib/protocol/servers";
import type { TaskTab } from "../shell/workspace.svelte";

export type TabInput = {
  session: string;
  pages: number;
  /** The servers its project lists for its copy; null where servers cannot run. */
  servers: ServerInfo[] | null;
  terminal: boolean;
  /** Its own `.html` pages, shown without a server. */
  sites?: number;
};

/** The servers that belong to the task: run in its copy or started by it, and not ended. */
export function ownServers(session: string, servers: ServerInfo[] | null): ServerInfo[] {
  return (servers ?? []).filter(
    (s) =>
      (s.work_dir === session || (s.started_by.kind === "agent" && s.started_by.session === session)) &&
      (s.status.state === "starting" || s.status.state === "ready"),
  );
}

export function extraTabs(input: TabInput): TaskTab[] {
  const tabs: TaskTab[] = [];
  if (input.pages > 0 || (input.sites ?? 0) > 0 || ownServers(input.session, input.servers).length > 0)
    tabs.push("preview");
  if (input.terminal) tabs.push("terminal");
  return tabs;
}
