// Whether this computer runs agents in a sandbox the core trusts, read once
// from the setup check and shared by the access chip, its menu and
// Settings > Access, with the person's sandbox switch where there is one
// (docs/specs/sandbox-switch.md). Unknown until the check answers: then
// nothing is promised, as without a sandbox.

import type { SetupReport } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { hereOf } from "./levels";
import type { Here } from "./words";

class Computer {
  here = $state<Here>({ sandbox: false, computer: "this computer" });
  /** Whether the check answered. */
  known = $state(false);
  /** Whether the person turned the sandbox on, where it has a switch; null: no switch. */
  switch = $state<boolean | null>(null);
  /** Why the sandbox is not there although it is on: its probe failed. */
  reason = $state<string | null>(null);
  readonly #transport: Transport;

  constructor(transport: Transport) {
    this.#transport = transport;
    void transport
      .call({ method: "setup.check", params: { project: null } })
      .then(({ data }) => this.#show(data))
      .catch(() => {});
  }

  /** Turns the sandbox on or off for tasks started from now on; throws the core's refusal. */
  async setSandbox(on: boolean): Promise<void> {
    const { data } = await this.#transport.call({ method: "setup.sandbox", params: { on } });
    this.#show(data);
  }

  #show(report: SetupReport): void {
    this.here = hereOf(report.sandbox);
    this.switch = report.sandbox_switch;
    this.reason = report.sandbox_switch && report.sandbox.state === "unavailable" ? report.sandbox.reason : null;
    this.known = true;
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
