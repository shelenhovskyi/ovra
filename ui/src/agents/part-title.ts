import type { SessionInfo } from "../lib/protocol/agents";

/**
 * A part's name for the person: the title its coordinator gave it (or the person's, or the agent's own), else its
 * id, which agents, the board and the branch use.
 */
export function partTitle(id: string, info: Pick<SessionInfo, "title" | "named"> | undefined): string {
  return info?.named && info.title.trim() ? info.title : id;
}
