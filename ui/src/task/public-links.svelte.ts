// The project's public links (docs/specs/tunnels.md): what Preview shows
// beside a server as "Public: <url>" with Stop. An agent opens them; the
// person stops them here.

import type { ProjectId, TunnelInfo } from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

export class PublicLinks {
  list = $state<TunnelInfo[]>([]);
  error = $state<string | null>(null);

  constructor(
    private readonly transport: Pick<Transport, "call">,
    private readonly project: ProjectId,
  ) {}

  /** The open link of one server, if any. */
  of(server: string): TunnelInfo | undefined {
    return this.list.find((t) => t.server === server);
  }

  async load(): Promise<void> {
    try {
      this.list = (await this.transport.call({ method: "tunnels.list", params: { project: this.project } })).data;
    } catch {
      // An older core: no links to show.
      this.list = [];
    }
  }

  async stop(link: TunnelInfo): Promise<void> {
    this.error = null;
    try {
      await this.transport.call({ method: "tunnels.close", params: { project: this.project, id: link.id } });
      this.list = this.list.filter((t) => t.id !== link.id);
    } catch (err) {
      // Closed meanwhile (its server stopped): the line just goes.
      if (err instanceof CoreError && err.code === "not_found") this.list = this.list.filter((t) => t.id !== link.id);
      else this.error = err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err);
    }
  }

  /** Keeps the list current; answers the unsubscribe. */
  follow(transport: Pick<Transport, "onEvent">): () => void {
    void this.load();
    return transport.onEvent((event) => {
      if (event.type === "tunnels.changed" && event.data.project === this.project) void this.load();
    });
  }
}
