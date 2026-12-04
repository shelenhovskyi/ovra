// The plan's usage windows as last heard from a Claude task, for the run
// settings panel (owner's pick A, 2026-12-04). Only a running Claude session
// can ask the plan (`agents.plan_usage`), so the panel shows the last answer
// and when it came; a failed ask keeps it.

import type { PlanWindow, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

class PlanUsageNow {
  /** The last answer; null before any. */
  windows = $state<PlanWindow[] | null>(null);
  /** When it came, ms since the epoch. */
  at = $state<number | null>(null);

  /** Asks the plan through `session`, or through the newest running Claude task. Resolves with the windows. */
  async ask(transport: Transport, session?: SessionId): Promise<PlanWindow[] | null> {
    try {
      const reply = await transport.call({ method: "agents.plan_usage", params: session ? { session } : {} });
      this.heard(reply.data.windows);
    } catch {
      // No Claude task runs, or an older claude: the last answer stays.
    }
    return this.windows;
  }

  heard(windows: PlanWindow[], now: number = Date.now()): void {
    this.windows = windows;
    this.at = now;
  }
}

export const planUsageNow = new PlanUsageNow();
