// Test-only fake of the core's `agents.history` and `projects.list`: filters
// `entries` by project and by words of the title or snippet, as the core does.

import type { HistoryEntry, SessionInfo } from "../lib/protocol";

export function entry(
  id: string,
  active: number | null,
  extra: Partial<SessionInfo> = {},
  snippet?: string,
): HistoryEntry {
  const from = snippet?.indexOf("[") ?? -1;
  const to = snippet?.indexOf("]") ?? -1;
  return {
    session: {
      id,
      project: "p1",
      agent: "claude",
      mode: "direct",
      status: { state: "stopped" },
      title: id,
      usage: { input_tokens: 0, output_tokens: 0, cost_micro_usd: null },
      resumable: true,
      billing: null,
      sandbox: null,
      sandbox_reported: false,
      account: null,
      active_ms: active,
      ...extra,
    },
    snippet: snippet ? { text: snippet.replace(/[[\]]/g, ""), from, to: to - 1 } : null,
  };
}
