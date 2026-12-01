// The window's link to the core, as the board's window shows it: nothing
// while it works, a full-window line when it is lost or refused.

import type { ConnectionStatus, Transport } from "../lib/transport";

export class Connection {
  status = $state<ConnectionStatus>("connecting");
  /** It worked once: a closed link is lost, not yet to come. */
  wasOpen = $state(false);

  /** Follows `transport`'s status; returns the way to stop. A transport without one is always open. */
  watch(transport: Transport): () => void {
    if (!transport.onStatus) {
      this.status = "open";
      this.wasOpen = true;
      return () => {};
    }
    return transport.onStatus((status) => {
      this.status = status;
      if (status === "open") this.wasOpen = true;
    });
  }
}
