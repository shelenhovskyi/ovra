import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { Limits, Load, PoolDevice, Request, ResponseFor, SetLimits } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import PaneTestHost from "./PaneTestHost.svelte";

const CALM: Load = {
  state: "calm",
  since_ms: 0,
  waiting_agents: 0,
  waiting_long: false,
  memory: {
    total_bytes: 0,
    available_bytes: 0,
    simulators_bytes: 0,
    agents_bytes: 0,
    swap_total_bytes: 0,
    swap_used_bytes: 0,
  },
};
const limit = (n: number) => ({ limit: n, default: n, min: 1, max: 8 });

class LimitsCore extends FakeAgentCore {
  limits: Limits = {
    level: "balanced",
    custom: false,
    agents: limit(3),
    builds: limit(2),
    devices: limit(2),
    memory_guard: true,
    idle_off_min: 5,
    idle_off_default: 5,
    auto_clean: false,
    steer_sims: false,
    battery_builds_wait: false,
  };
  sets: SetLimits[] = [];

  override async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    switch (request.method) {
      case "computer.get":
        return { type: "computer.limits", data: this.limits } as ResponseFor<R>;
      case "computer.set": {
        const set = request.params;
        this.sets.push(set);
        const battery = set.battery_agents === undefined ? this.limits.battery_agents : set.battery_agents || undefined;
        this.limits = {
          ...this.limits,
          battery_agents: battery,
          battery_builds_wait: battery === undefined ? false : (set.battery_builds_wait ?? true),
        };
        return { type: "computer.limits", data: this.limits } as ResponseFor<R>;
      }
      case "computer.load":
        return { type: "computer.load", data: CALM } as ResponseFor<R>;
      case "computer.devices":
        return { type: "computer.devices", data: [] as PoolDevice[] } as ResponseFor<R>;
      default:
        return super.call(request);
    }
  }
}

let app: Record<string, unknown> | null = null;
const target = document.createElement("div");

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    flushSync();
    await Promise.resolve();
  }
  flushSync();
}

it("turns on fewer agents on battery with two, and builds wait", async () => {
  document.body.append(target);
  const core = new LimitsCore();
  app = mount(PaneTestHost, { target, props: { transport: core, workspace: new Workspace() } });
  await settle();
  const field = () => target.querySelector<HTMLInputElement>("#computer-battery-agents");
  // Off by default: only the switch shows.
  expect(field()).toBeNull();
  target.querySelector<HTMLInputElement>("[data-testid=computer-battery]")?.click();
  await settle();
  expect(core.sets).toEqual([{ battery_agents: 2 }]);
  expect(field()?.value).toBe("2");
  const builds = [...target.querySelectorAll("label")].find((l) => l.textContent?.includes("Builds wait on battery"));
  expect(builds?.querySelector("input")?.checked).toBe(true);

  const input = field();
  if (!input) throw new Error("no field");
  input.value = "1";
  input.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(core.sets.at(-1)).toEqual({ battery_agents: 1 });

  target.querySelector<HTMLInputElement>("[data-testid=computer-battery]")?.click();
  await settle();
  expect(core.sets.at(-1)).toEqual({ battery_agents: 0 });
  expect(field()).toBeNull();
});
