// How much of the computer agents may use, for the whole app
// (docs/specs/computer-limits.md): the limits, the load word, and the
// projects' own simulators. One per transport.

import { unowned } from "../kit/unowned.svelte";
import type { CoreEvent, Limits, Load, PoolDevice, SetLimits } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export class ComputerState {
  readonly #transport: Transport;
  limits = $state<Limits | null>(null);
  load = $state<Load | null>(null);
  devices = $state<PoolDevice[]>([]);
  /** Simulators being cleaned now. */
  cleaning = $state<string[]>([]);

  constructor(transport: Transport) {
    this.#transport = transport;
    transport.onEvent((event) => this.apply(event));
    void this.refresh();
  }

  /** Something to say in the top bar: load, a long wait, or a simulator that grew. */
  get grown(): PoolDevice[] {
    return this.devices.filter((d) => d.grown);
  }

  async refresh(): Promise<void> {
    try {
      const [limits, load, devices] = await Promise.all([
        this.#transport.call({ method: "computer.get" }),
        this.#transport.call({ method: "computer.load" }),
        this.#transport.call({ method: "computer.devices" }),
      ]);
      this.limits = limits.data;
      this.load = load.data;
      this.devices = devices.data;
    } catch {
      // A front end without the computer domain shows nothing.
    }
  }

  async set(change: SetLimits): Promise<void> {
    const { data } = await this.#transport.call({ method: "computer.set", params: change });
    this.limits = data;
  }

  async idleOff(): Promise<number> {
    const { data } = await this.#transport.call({ method: "computer.idle_devices_off" });
    return data.stopped;
  }

  async clean(device: string): Promise<void> {
    this.cleaning = [...this.cleaning, device];
    try {
      const { data } = await this.#transport.call({ method: "computer.clean_device", params: { device } });
      this.devices = data;
    } finally {
      this.cleaning = this.cleaning.filter((d) => d !== device);
    }
  }

  apply(event: CoreEvent): void {
    if (event.type === "computer.changed") this.limits = event.data;
    else if (event.type === "computer.load") this.load = event.data;
    else if (event.type === "computer.devices") this.devices = event.data;
  }
}

const instances = new WeakMap<Transport, ComputerState>();

export function computerState(transport: Transport): ComputerState {
  let found = instances.get(transport);
  if (!found) {
    found = unowned(() => new ComputerState(transport));
    instances.set(transport, found);
  }
  return found;
}
