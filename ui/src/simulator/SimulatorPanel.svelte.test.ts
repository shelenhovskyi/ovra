import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { SimulatorStatus } from "../lib/protocol/simulator";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

// jsdom has no ResizeObserver, which `bind:clientWidth` uses.
globalThis.ResizeObserver ??= class {
  observe(): void {}
  unobserve(): void {}
  disconnect(): void {}
} as unknown as typeof ResizeObserver;

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  vi.useRealTimers();
});

const PNG = "iVBORw0KGgo=";
const running = (): SimulatorStatus => ({
  available: true,
  touch: true,
  mobile: true,
  shared: ["A"],
  devices: [{ id: "A", name: "iPhone 16", runtime: "iOS 18.2", booted: true }],
});

it("keeps the screen and its refresh when a new status says the same", async () => {
  vi.useFakeTimers();
  const methods: string[] = [];
  const transport: Transport = {
    call: ((request: { method: string }) => {
      methods.push(request.method);
      return Promise.resolve({ type: "simulator.screen", data: { png: PNG, width: 9, height: 19 } });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const props = $state({ transport, workspace: new Workspace(), status: running() });
  app = mount(TestHost, { target: document.body, props });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  expect(document.querySelector('[data-testid="simulator-screen"]')).not.toBeNull();
  expect(methods).toEqual(["simulator.screen"]);

  // Side asks again every few seconds: an equal answer leaves the screen as it is.
  props.status = running();
  flushSync();
  expect(document.querySelector('[data-testid="simulator-screen"]')).not.toBeNull();
  expect(methods).toEqual(["simulator.screen"]);
  await vi.advanceTimersByTimeAsync(250);
  expect(methods).toEqual(["simulator.screen", "simulator.screen"]);
});

it("says in the stage why the screen does not show, without the error code", async () => {
  vi.useFakeTimers();
  const transport: Transport = {
    call: (() =>
      Promise.reject(
        new CoreError({ code: "internal", message: "Read-only file system" }),
      )) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), status: running() } });
  flushSync();
  expect(document.querySelector('[data-testid="simulator-wait"]')?.textContent?.trim()).toBe("Waiting for the screen");
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  expect(document.querySelector('[data-testid="simulator-wait"]')?.textContent?.trim()).toBe(
    "The screen does not show: Read-only file system. Stop and start the simulator to try again.",
  );
  expect(document.querySelector('[role="alert"]')).toBeNull();
});
