import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { SimulatorStatus } from "../lib/protocol/simulator";
import { CoreError, type Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { handleShowTerminal } from "../terminal/open-in";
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
      return Promise.resolve({
        type: "simulator.screen",
        data: { png: PNG, width: 9, height: 19 },
      });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const props = $state({
    transport,
    workspace: new Workspace(),
    status: running(),
  });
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

it("installs AXe in the project's terminal and shows it there", async () => {
  vi.useFakeTimers();
  const calls: { method: string; params?: unknown }[] = [];
  const transport: Transport = {
    call: ((request: { method: string; params?: unknown }) => {
      calls.push(request);
      if (request.method === "simulator.install_axe")
        return Promise.resolve({
          type: "terminals.opened",
          data: { id: "t1" },
        });
      return Promise.resolve({
        type: "simulator.screen",
        data: { png: PNG, width: 9, height: 19 },
      });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const shown: string[] = [];
  const stop = handleShowTerminal((id, title) => {
    shown.push(`${id} ${title}`);
    return true;
  });
  const workspace = new Workspace();
  app = mount(TestHost, {
    target: document.body,
    props: { transport, workspace, status: { ...running(), touch: false } },
  });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const install = [...document.querySelectorAll("button")].find((b) => b.textContent === "Install AXe");
  install?.click();
  await vi.advanceTimersByTimeAsync(0);
  stop();
  expect(calls.find((c) => c.method === "simulator.install_axe")?.params).toEqual({
    project: "p1",
    size: { cols: 100, rows: 30 },
  });
  expect(shown).toEqual(["t1 Install AXe"]);
  expect(workspace.side).toMatchObject({
    open: true,
    tab: "terminal",
    scope: "project",
  });
});

it("passes Backspace on as a key after the text typed before it", async () => {
  vi.useFakeTimers();
  const inputs: unknown[] = [];
  let typing: (() => void) | null = null;
  const transport: Transport = {
    call: ((request: { method: string; params?: { input?: { kind: string } } }) => {
      if (request.method === "simulator.input") {
        inputs.push(request.params?.input);
        // The text is still being typed when the key comes.
        if (request.params?.input?.kind === "text") return new Promise((done) => (typing = () => done({ type: "ok" })));
        return Promise.resolve({ type: "ok" });
      }
      return Promise.resolve({
        type: "simulator.screen",
        data: { png: PNG, width: 9, height: 19 },
      });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, {
    target: document.body,
    props: { transport, workspace: new Workspace(), status: running() },
  });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const stage = document.querySelector('[data-testid="simulator-stage"]');
  for (const key of ["2", ",", "Backspace"]) stage?.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  await vi.advanceTimersByTimeAsync(0);
  expect(inputs).toEqual([{ kind: "text", text: "2," }]);
  (typing as (() => void) | null)?.();
  await vi.advanceTimersByTimeAsync(0);
  expect(inputs).toEqual([
    { kind: "text", text: "2," },
    { kind: "key", key: "backspace" },
  ]);
});
