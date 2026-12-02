// Conversations from a terminal (docs/specs/terminal-sessions.md): the
// person's own Claude conversations in the project's main checkout that Ovra
// did not start. Earlier lists them; taking one makes it a stopped task whose
// next message continues it.

import type { ProjectId, TerminalConversation } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export class FromTerminal {
  list = $state<TerminalConversation[]>([]);
  error = $state<string | null>(null);

  constructor(
    private readonly transport: Transport,
    private readonly project: ProjectId,
  ) {}

  async load(): Promise<void> {
    try {
      const { data } = await this.transport.call({ method: "agents.from_terminal", params: { project: this.project } });
      this.list = data;
      this.error = null;
    } catch (err) {
      this.error = `Could not read the terminal's conversations: ${err instanceof Error ? err.message : String(err)}`;
    }
  }

  /** The conversations whose name has every word of `query`. */
  matching(query: string): TerminalConversation[] {
    const words = query.toLowerCase().split(/\s+/).filter(Boolean);
    return this.list.filter((c) => words.every((w) => c.title.toLowerCase().includes(w)));
  }

  /** Takes `id` out of the list once Ovra took it in. */
  taken(id: string): void {
    this.list = this.list.filter((c) => c.id !== id);
  }
}
