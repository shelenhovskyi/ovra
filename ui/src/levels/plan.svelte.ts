// The plan's usage windows as last heard from a Claude task, for the run
// settings panel (owner's pick A, 2026-12-04). Only a running Claude session
// can ask the plan (`agents.plan_usage`), so the panel shows the last answer
// and when it came; a failed ask keeps it. Each account pays from its own
// plan, so answers are kept per account and never shown for another one.

import type { PlanWindow, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** One account's last answer. */
export interface Heard {
  windows: PlanWindow[];
  /** When it came, ms since the epoch. */
  at: number;
}

class PlanUsageNow {
  /** By account id ("default" for the built-in one). */
  #by = $state<Record<string, Heard>>({});

  /** `account`'s last answer; null before any. */
  of(account: string): Heard | null {
    return this.#by[account] ?? null;
  }

  /** Asks `account`'s plan, through `session` when given (it runs with that account). Resolves with its windows. */
  async ask(transport: Transport, account: string, session?: SessionId): Promise<PlanWindow[] | null> {
    try {
      const reply = await transport.call({ method: "agents.plan_usage", params: session ? { session } : { account } });
      this.heard(account, reply.data.windows);
    } catch {
      // No task of this account runs, or an older claude: the last answer stays.
    }
    return this.of(account)?.windows ?? null;
  }

  heard(account: string, windows: PlanWindow[], now: number = Date.now()): void {
    this.#by = { ...this.#by, [account]: { windows, at: now } };
  }
}

export const planUsageNow = new PlanUsageNow();
