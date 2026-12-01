// Whether this computer runs agents in a sandbox the core trusts, read once
// from the setup check and shared by the access chip, its menu and
// Settings > Access. Unknown until the check answers: then nothing is
// promised, as without a sandbox.

import type { Transport } from "../lib/transport";
import { hereOf } from "./levels";
import type { Here } from "./words";

class Computer {
  here = $state<Here>({ sandbox: false, computer: "this computer" });
  /** Whether the check answered. */
  known = $state(false);

  constructor(transport: Transport) {
    void transport
      .call({ method: "setup.check", params: { project: null } })
      .then(({ data }) => {
        this.here = hereOf(data.sandbox);
        this.known = true;
      })
      .catch(() => {});
  }
}

const computers = new WeakMap<Transport, Computer>();

/** The one per transport. */
export function thisComputer(transport: Transport): Computer {
  let computer = computers.get(transport);
  if (!computer) {
    computer = new Computer(transport);
    computers.set(transport, computer);
  }
  return computer;
}
