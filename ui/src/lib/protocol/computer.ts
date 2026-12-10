// Mirrors crates/core/src/protocol/computer.rs: how much of the computer
// agents may use, for the whole app (docs/specs/computer-limits.md).

import type { AgentLimit, SessionId } from "./agents";
import type { ProjectId } from "./projects";
import type { DeviceId } from "./simulator";
import type { Computer } from "./team";

/** The limits now, as Settings > Computer shows them. */
export type Limits = {
  level: Computer;
  /** The person set a number of their own. */
  custom: boolean;
  /** Agents at once, all projects together. */
  agents: AgentLimit;
  builds: AgentLimit;
  /** Simulators and emulators running. */
  devices: AgentLimit;
  /** "Wait when memory is short". */
  memory_guard: boolean;
  /** Minutes before an idle simulator an agent started is turned off, 0 never. */
  idle_off_min: number;
  idle_off_default: number;
  /** The projects' own simulators that grew are cleaned without asking. */
  auto_clean: boolean;
  /** Agents reuse the project's simulators and never delete one. */
  steer_sims: boolean;
  /** "On battery: at most N agents at once"; absent while off. */
  battery_agents?: number;
  /** With it on, new builds wait while on battery. */
  battery_builds_wait: boolean;
};

/** What computer.set changes; what is left out stays. */
export type SetLimits = {
  level?: Computer;
  agents?: number;
  builds?: number;
  devices?: number;
  memory_guard?: boolean;
  idle_off_min?: number;
  auto_clean?: boolean;
  steer_sims?: boolean;
  /** Agents at once on battery, 0 turns the limit off. */
  battery_agents?: number;
  battery_builds_wait?: boolean;
};

/** The top bar's word: nothing while calm. */
export type LoadState = "calm" | "memory_short" | "busy";

export type WaitFor = "build" | "device" | "memory";

/** An agent's build or boot that waits. */
export type Wait = { session: SessionId; what: WaitFor; place: number };

export type MemoryUse = {
  total_bytes: number;
  available_bytes: number;
  simulators_bytes: number;
  agents_bytes: number;
  swap_total_bytes: number;
  swap_used_bytes: number;
};

export type Load = {
  state: LoadState;
  /** Since when (ms since the epoch), 0 while calm. */
  since_ms: number;
  waiting_agents: number;
  waits?: Wait[];
  /** Something has waited for over a minute. */
  waiting_long: boolean;
  memory: MemoryUse;
};

/** A simulator a project's agents keep to reuse. */
export type PoolDevice = {
  device: DeviceId;
  name: string;
  project: ProjectId;
  bytes?: number;
  used_ms: number;
  /** Over the size, or unused for long: worth cleaning. */
  grown: boolean;
  /** Ovra cleaned it by itself at this time. */
  cleaned_ms?: number;
};

export type ComputerRequest =
  | { method: "computer.get" }
  | { method: "computer.set"; params: SetLimits }
  | { method: "computer.load" }
  | { method: "computer.idle_devices_off" }
  | { method: "computer.devices" }
  | { method: "computer.clean_device"; params: { device: DeviceId } };

export type ComputerResponse =
  | { type: "computer.limits"; data: Limits }
  | { type: "computer.load"; data: Load }
  | { type: "computer.stopped"; data: { stopped: number } }
  | { type: "computer.devices"; data: PoolDevice[] };

export type ComputerEvent =
  | { type: "computer.changed"; data: Limits }
  | { type: "computer.load"; data: Load }
  | { type: "computer.devices"; data: PoolDevice[] };

export type ComputerResponseFor<M extends ComputerRequest["method"]> = M extends "computer.get" | "computer.set"
  ? Extract<ComputerResponse, { type: "computer.limits" }>
  : M extends "computer.load"
    ? Extract<ComputerResponse, { type: "computer.load" }>
    : M extends "computer.idle_devices_off"
      ? Extract<ComputerResponse, { type: "computer.stopped" }>
      : Extract<ComputerResponse, { type: "computer.devices" }>;
