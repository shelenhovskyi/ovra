import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { SimulatorStatus } from "../lib/protocol/simulator";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import XcodeTestHost from "./XcodeTestHost.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
});

const status = (over: Partial<SimulatorStatus>): SimulatorStatus => ({
  available: true,
  touch: true,
  mobile: true,
  shared: [],
  uses: [],
  elsewhere: [],
  devices: [],
  xcode_tools: true,
  xcode_tools_on: false,
  ...over,
});

async function shown(answer: SimulatorStatus, calls: unknown[] = [], refuse = false): Promise<HTMLInputElement | null> {
  const transport: Transport = {
    call: ((request: { method: string; params: unknown }) => {
      calls.push(request);
      if (request.method === "simulator.status") return Promise.resolve({ type: "simulator.status", data: answer });
      if (refuse) return Promise.reject(new Error("this project's .mcp.json has its own xcode server"));
      return Promise.resolve({ type: "ok" });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "p1", root: "/p1", last_opened_ms: null, trusted: false };
  app = mount(XcodeTestHost, { target: document.body, props: { transport, workspace } });
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
  return document.querySelector<HTMLInputElement>('[data-testid="xcode-tools"]');
}

it("shows one switch only in a mobile project whose Xcode has tools, and turns them on", async () => {
  const calls: unknown[] = [];
  const box = await shown(status({}), calls);
  expect(box?.checked).toBe(false);
  box?.click();
  await Promise.resolve();
  flushSync();
  expect(calls.at(-1)).toEqual({ method: "simulator.use_xcode_tools", params: { project: "p1", on: true } });
  expect(box?.checked).toBe(true);
});

it("stays hidden without Xcode's tools or outside a mobile project", async () => {
  expect(await shown(status({ xcode_tools: false }))).toBeNull();
  if (app) unmount(app);
  app = null;
  expect(await shown(status({ mobile: false }))).toBeNull();
});

it("shows the switch off again when turning on fails, with why", async () => {
  const box = await shown(status({}), [], true);
  box?.click();
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
  expect(box?.checked).toBe(false);
  expect(document.querySelector('[role="alert"]')?.textContent).toContain("its own xcode server");
});
