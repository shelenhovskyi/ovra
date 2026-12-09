// Where a task's conversation opens from a report the Coordinator retold (owner, 2026-12-09): the lead's own words
// it reported. Pure.

import type { AgentMessage } from "../lib/protocol";

/**
 * The index of the lead's last message written by `at_ms` (a report is written as the lead ends its turn), not a
 * subagent's; one without a time counts as written by then. Null when the lead wrote nothing by then.
 */
export function reportAt(messages: readonly AgentMessage[], at_ms: number): number | null {
  for (let n = messages.length - 1; n >= 0; n--) {
    const m = messages[n];
    if (m?.kind === "assistant_text" && !m.parent && (m.at_ms === undefined || m.at_ms <= at_ms)) return n;
  }
  return null;
}
