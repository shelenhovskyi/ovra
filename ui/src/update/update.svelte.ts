// Ovra's own updates as the core reports them (`update.*`,
// docs/specs/updates.md): one per transport, for the top bar's Restart to
// update / What's new and Settings > About.

import type { UpdateChannel, UpdateState } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export class Updates {
  readonly #transport: Transport;
  state = $state<UpdateState | null>(null);

  constructor(transport: Transport) {
    this.#transport = transport;
    transport.onEvent((event) => {
      if (event.type === "update.changed") this.state = event.data;
      else if (event.type === "info.resync") void this.#ask({ method: "update.get" });
    });
    void this.#ask({ method: "update.get" });
  }

  async #ask(
    request:
      | { method: "update.get" }
      | { method: "update.check" }
      | { method: "update.seen" }
      | { method: "update.set_channel"; params: { channel: UpdateChannel } },
  ): Promise<void> {
    try {
      this.state = (await this.#transport.call(request)).data;
    } catch {
      // A core without `update.*` (an older daemon) shows nothing.
    }
  }

  check(): Promise<void> {
    return this.#ask({ method: "update.check" });
  }

  seen(): Promise<void> {
    return this.#ask({ method: "update.seen" });
  }

  setChannel(channel: UpdateChannel): Promise<void> {
    return this.#ask({ method: "update.set_channel", params: { channel } });
  }

  /** Saves unsaved editor text to drafts, as a reload does, then installs and restarts. */
  async restart(): Promise<void> {
    window.dispatchEvent(new Event("pagehide"));
    this.state = (await this.#transport.call({ method: "update.restart" })).data;
  }
}

const instances = new WeakMap<Transport, Updates>();

export function updates(transport: Transport): Updates {
  let found = instances.get(transport);
  if (!found) {
    found = new Updates(transport);
    instances.set(transport, found);
  }
  return found;
}
