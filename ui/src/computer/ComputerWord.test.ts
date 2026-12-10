import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { Limits, Load, PoolDevice, Request, ResponseFor } from "../lib/protocol";
import { settings } from "../settings/panes.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

const GB = 2 ** 30;
const limit = (n: number) => ({ limit: n, default: n, min: 1, max: 8 });
const LIMITS: Limits = {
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
const CALM: Load = {
  state: "calm",
  since_ms: 0,
  waiting_agents: 0,
  waiting_long: false,
  memory: {
    total_bytes: 24 * GB,
    available_bytes: 2 * GB,
    simulators_bytes: 8 * GB,
    agents_bytes: 2 * GB,
    swap_total_bytes: 20 * GB,
    swap_used_bytes: 18 * GB,
  },
};
const IPHONE: PoolDevice = { device: "A1", name: "iPhone 17", project: "p1", bytes: 12 * GB, used_ms: 1, grown: true };

class ComputerCore extends FakeAgentCore {
  devices: PoolDevice[] = [];
  asked: string[] = [];

  override async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    switch (request.method) {
      case "computer.get":
        return { type: "computer.limits", data: LIMITS } as ResponseFor<R>;
      case "computer.load":
        return { type: "computer.load", data: CALM } as ResponseFor<R>;
      case "computer.devices":
        return { type: "computer.devices", data: this.devices } as ResponseFor<R>;
      case "computer.clean_device":
        this.asked.push(request.method);
        this.devices = this.devices.map((d) => ({ ...d, grown: false, bytes: GB }));
        return { type: "computer.devices", data: this.devices } as ResponseFor<R>;
      case "computer.idle_devices_off":
        this.asked.push(request.method);
        return { type: "computer.stopped", data: { stopped: 2 } } as ResponseFor<R>;
      default:
        return super.call(request);
    }
  }
}

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  settingsWindow.close(false);
});

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i++) {
    flushSync();
    await Promise.resolve();
  }
  flushSync();
}

const word = () => target.querySelector<HTMLButtonElement>("[data-testid=computer-word]");
const text = (el: Element | null | undefined) => el?.textContent?.replace(/\s+/g, " ").trim();

it("says nothing while calm, and the word under load opens what takes memory", async () => {
  const core = new ComputerCore();
  app = mount(TestHost, { props: { transport: core, workspace: new Workspace() }, target });
  await settle();
  expect(word()).toBeNull();

  core.emit({ type: "computer.load", data: { ...CALM, state: "memory_short", since_ms: 5 } });
  await settle();
  expect(text(word())).toBe("Memory short");
  word()?.click();
  await settle();
  const popover = text(target.querySelector("[data-testid=computer-popover]"));
  expect(popover).toContain("Simulators8.0 GB");
  expect(popover).toContain("Swap18 GB of 20 GB");

  [...target.querySelectorAll("button")].find((b) => b.textContent === "Turn off idle simulators")?.click();
  await settle();
  expect(core.asked).toEqual(["computer.idle_devices_off"]);
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Change limits…")?.click();
  await settle();
  expect(settings.pane).toBe("computer");
  expect(settingsWindow.open).toBe(true);
});

it("a simulator that grew shows with Clean beside it, and goes once cleaned", async () => {
  const core = new ComputerCore();
  core.devices = [IPHONE];
  app = mount(TestHost, { props: { transport: core, workspace: new Workspace() }, target });
  await settle();
  const grown = target.querySelector("[data-testid=computer-grown]");
  expect(text(grown)).toBe("iPhone 17 grew to 12 GBClean");
  [...(grown?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Clean")?.click();
  await settle();
  expect(core.asked).toEqual(["computer.clean_device"]);
  expect(target.querySelector("[data-testid=computer-grown]")).toBeNull();
});
