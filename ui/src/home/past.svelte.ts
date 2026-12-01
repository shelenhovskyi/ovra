// Earlier tasks (docs/specs/redesign-board.md, H6): the project's tasks,
// newest activity first, found by any word (`agents.history`). Archived
// ones are here too; opening one shows it on the board again.

import type { HistoryEntry, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** How long typing pauses before the search runs. */
export const PAUSE_MS = 150;

export class PastTasks {
  query = $state("");
  entries = $state<HistoryEntry[]>([]);
  loading = $state(true);
  error = $state<string | null>(null);
  /** The latest search: older replies are stale. */
  private asked = 0;

  constructor(
    private readonly transport: Transport,
    private readonly project: ProjectId,
  ) {}

  /** Searches for `words` now; a reply to an older search is dropped. */
  async search(words: string): Promise<void> {
    const mine = ++this.asked;
    this.loading = true;
    try {
      const { data } = await this.transport.call({
        method: "agents.history",
        params: { query: words, project: this.project },
      });
      if (mine !== this.asked) return;
      this.entries = data;
      this.error = null;
    } catch (err) {
      if (mine === this.asked) this.error = `Could not search: ${err instanceof Error ? err.message : String(err)}`;
    } finally {
      if (mine === this.asked) this.loading = false;
    }
  }
}
