import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { handOffs } from "../home/hand-off.svelte";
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

/** A decoded frame: the bytes it came from, and whether its memory was let go. */
type Bitmap = { bytes: string; width: number; height: number; closed: boolean; close(): void };
let decoded: Bitmap[] = [];
let drawn: Bitmap[] = [];
beforeEach(() => {
  decoded = [];
  drawn = [];
  vi.stubGlobal("createImageBitmap", async (blob: Blob) => {
    const bitmap: Bitmap = {
      bytes: await blob.text(),
      width: 9,
      height: 19,
      closed: false,
      close() {
        this.closed = true;
      },
    };
    decoded.push(bitmap);
    return bitmap;
  });
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue({
    drawImage: (bitmap: Bitmap) => drawn.push(bitmap),
  } as unknown as CanvasRenderingContext2D);
});

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

const PNG = "iVBORw0KGgo=";
/** A screenshot without a stream: the tab asks again after a pause. */
const SCREENSHOT = { image: PNG, mime: "image/png", width: 9, height: 19, seq: 0 };
const running = (): SimulatorStatus => ({
  available: true,
  touch: true,
  mobile: true,
  xcode_tools: false,
  xcode_tools_on: false,
  shared: ["A"],
  uses: [],
  elsewhere: [],
  devices: [{ id: "A", name: "iPhone 16", runtime: "iOS 18.2", booted: true }],
});

it("keeps the screen and its refresh when a new status says the same", async () => {
  vi.useFakeTimers();
  const methods: string[] = [];
  const transport: Transport = {
    call: ((request: { method: string }) => {
      if (request.method === "simulator.frame") methods.push(request.method);
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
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
  expect(methods).toEqual(["simulator.frame"]);

  // Side asks again every few seconds: an equal answer leaves the screen as it is.
  props.status = running();
  flushSync();
  expect(document.querySelector('[data-testid="simulator-screen"]')).not.toBeNull();
  expect(methods).toEqual(["simulator.frame"]);
  await vi.advanceTimersByTimeAsync(30);
  expect(methods).toEqual(["simulator.frame", "simulator.frame"]);
});

it("asks a stream for the frame after the one it shows, at once", async () => {
  vi.useFakeTimers();
  const asked: number[] = [];
  let seq = 0;
  const transport: Transport = {
    call: ((request: { method: string; params?: { after?: number } }) => {
      if (request.method !== "simulator.frame") return Promise.resolve({ type: "ok" });
      asked.push(request.params?.after ?? 0);
      // A still screen: the second frame comes again for the third ask.
      seq = Math.min(seq + 1, 2);
      return Promise.resolve({
        type: "simulator.frame",
        data: { ...SCREENSHOT, mime: "image/jpeg", image: btoa(`frame ${seq}`), seq },
      });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), status: running() } });
  for (let i = 0; i < 3; i++) await vi.advanceTimersByTimeAsync(1);
  flushSync();
  expect(asked.slice(0, 3)).toEqual([0, 1, 2]);
  expect(drawn.at(-1)?.bytes).toBe("frame 2");
  // Each frame lets the one before go: a stream must not pile up decoded images.
  expect(decoded.map((bitmap) => bitmap.closed)).toEqual([true, false]);
  unmount(app);
  app = null;
  expect(decoded.every((bitmap) => bitmap.closed)).toBe(true);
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

it("installs AXe in the tab and says when taps work", async () => {
  vi.useFakeTimers();
  let done: (() => void) | null = null;
  const transport: Transport = {
    call: ((request: { method: string }) => {
      if (request.method === "simulator.install_axe") return new Promise((ok) => (done = () => ok({ type: "ok" })));
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const props = $state({ transport, workspace: new Workspace(), status: { ...running(), touch: false } });
  app = mount(TestHost, { target: document.body, props });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const line = () => document.querySelector('[data-testid="simulator-axe"]')?.textContent?.trim();
  [...document.querySelectorAll("button")].find((b) => b.textContent === "Install AXe")?.click();
  flushSync();
  expect(line()).toBe("Installing AXe with Homebrew…");
  (done as (() => void) | null)?.();
  await vi.advanceTimersByTimeAsync(0);
  props.status = running();
  flushSync();
  expect(line()).toBe("AXe is installed.");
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
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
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

it("shows a crash that comes while the tab shows and hands it to the Coordinator", async () => {
  vi.useFakeTimers();
  const crash = (id: string) => ({
    id,
    time: "2026-12-06 18:00:01.00 +0000",
    app: "Demo",
    bundle: "com.example.demo",
    exception: "EXC_BREAKPOINT (SIGTRAP)",
    reason: "Fatal error: Index out of range",
    frames: ["Demo ListView.body.getter + 120"],
  });
  let reports = [crash("old.ips")];
  const transport: Transport = {
    call: ((request: { method: string }) => {
      if (request.method === "simulator.crashes")
        return Promise.resolve({ type: "simulator.crashes", data: { crashes: reports } });
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), status: running() } });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const line = () => document.querySelector('[data-testid="simulator-crash"]');
  // One from before the tab opened is not shown.
  await vi.advanceTimersByTimeAsync(3000);
  flushSync();
  expect(line()).toBeNull();
  reports = [crash("new.ips"), crash("old.ips")];
  await vi.advanceTimersByTimeAsync(3000);
  flushSync();
  expect(line()?.textContent).toContain("Demo crashed: EXC_BREAKPOINT (SIGTRAP)");
  [...document.querySelectorAll("button")].find((b) => b.textContent === "Ask the agent to fix")?.click();
  flushSync();
  expect(handOffs.waiting).toEqual({
    text: "An app crashed on the iPhone 16 simulator (EXC_BREAKPOINT (SIGTRAP)). Read the report with simulator_crashes and fix it.",
    how: "coordinator",
  });
  expect(line()).toBeNull();
  // Not again on the next read.
  await vi.advanceTimersByTimeAsync(3000);
  flushSync();
  expect(line()).toBeNull();
  handOffs.waiting = null;
});

it("drags a held finger live: down, moves, up, instead of one swipe after release", async () => {
  vi.useFakeTimers();
  const inputs: { kind: string; phase?: string }[] = [];
  const transport: Transport = {
    call: ((request: { method: string; params?: { input?: { kind: string; phase?: string } } }) => {
      if (request.method === "simulator.input" && request.params?.input) inputs.push(request.params.input);
      if (request.method === "simulator.input") return Promise.resolve({ type: "ok" });
      if (request.method === "simulator.crashes")
        return Promise.resolve({ type: "simulator.crashes", data: { crashes: [] } });
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, {
    target: document.body,
    props: { transport, workspace: new Workspace(), status: running() },
  });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const screen = document.querySelector('[data-testid="simulator-screen"]');
  if (screen) screen.getBoundingClientRect = () => ({ left: 0, top: 0, width: 90, height: 190 }) as DOMRect;
  const pointer = (type: string, y: number) =>
    new MouseEvent(type, { bubbles: true, button: 0, clientX: 45, clientY: y });
  screen?.dispatchEvent(pointer("pointerdown", 150));
  screen?.dispatchEvent(pointer("pointermove", 100));
  await vi.advanceTimersByTimeAsync(0);
  screen?.dispatchEvent(pointer("pointerup", 100));
  await vi.advanceTimersByTimeAsync(0);
  expect(inputs.map((i) => `${i.kind} ${i.phase}`)).toEqual(["touch down", "touch move", "touch up"]);
});

it("sends a click as one tap and puts a finger down only for a long press", async () => {
  vi.useFakeTimers();
  const inputs: { kind: string; phase?: string }[] = [];
  const transport: Transport = {
    call: ((request: { method: string; params?: { input?: { kind: string; phase?: string } } }) => {
      if (request.method === "simulator.input" && request.params?.input) inputs.push(request.params.input);
      if (request.method === "simulator.input") return Promise.resolve({ type: "ok" });
      if (request.method === "simulator.crashes")
        return Promise.resolve({ type: "simulator.crashes", data: { crashes: [] } });
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, {
    target: document.body,
    props: { transport, workspace: new Workspace(), status: running() },
  });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const screen = document.querySelector('[data-testid="simulator-screen"]');
  if (screen) screen.getBoundingClientRect = () => ({ left: 0, top: 0, width: 90, height: 190 }) as DOMRect;
  const pointer = (type: string, y: number) =>
    new MouseEvent(type, { bubbles: true, button: 0, clientX: 45, clientY: y });
  screen?.dispatchEvent(pointer("pointerdown", 150));
  screen?.dispatchEvent(pointer("pointermove", 152));
  screen?.dispatchEvent(pointer("pointerup", 152));
  await vi.advanceTimersByTimeAsync(0);
  expect(inputs.map((i) => i.kind)).toEqual(["tap"]);
  screen?.dispatchEvent(pointer("pointerdown", 150));
  await vi.advanceTimersByTimeAsync(300);
  screen?.dispatchEvent(pointer("pointerup", 150));
  await vi.advanceTimersByTimeAsync(0);
  expect(inputs.slice(1).map((i) => `${i.kind} ${i.phase}`)).toEqual(["touch down", "touch up"]);
});

it("puts no native tooltip on the phone, which fills the side; the device name has the hint", async () => {
  vi.useFakeTimers();
  const transport: Transport = {
    call: (() => Promise.resolve({ type: "simulator.frame", data: SCREENSHOT })) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), status: running() } });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const stage = document.querySelector('[data-testid="simulator-stage"]');
  expect(stage?.hasAttribute("title")).toBe(false);
  const hint = document.getElementById(stage?.getAttribute("aria-describedby") ?? "");
  expect(hint?.textContent).toBe("Click to tap, drag to swipe, type to enter text");
  expect(document.querySelector(".sim .row .name")?.getAttribute("title")).toBe(
    "iOS 18.2\nClick to tap, drag to swipe, type to enter text",
  );
});

it("says whose simulator shows when only another project's runs, and does not offer to take it", async () => {
  vi.useFakeTimers();
  const transport: Transport = {
    call: (() => Promise.resolve({ type: "simulator.frame", data: SCREENSHOT })) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const status = { ...running(), shared: [], elsewhere: [{ device: "A", project: "p2" }] };
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), status } });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  expect(document.querySelector('[data-testid="simulator-whose"]')?.textContent).toBe("from another project");
  const buttons = [...document.querySelectorAll(".sim .row button")].map((b) => b.textContent?.trim());
  expect(buttons).not.toContain("Let agents use it");
});

it("offers the app's data from before an agent's run back with one press", async () => {
  vi.useFakeTimers();
  const now = Date.now();
  let copies = [
    { id: `${now - 60_000}-run`, bundle: "com.example.mail", taken_ms: now - 60_000, before_restore: false },
  ];
  const restored: unknown[] = [];
  const transport: Transport = {
    call: ((request: { method: string; params?: unknown }) => {
      if (request.method === "simulator.saved") return Promise.resolve({ type: "simulator.saved", data: { copies } });
      if (request.method === "simulator.restore") {
        restored.push(request.params);
        copies = [{ id: `${now}-undo`, bundle: "com.example.mail", taken_ms: now, before_restore: true }, ...copies];
        return Promise.resolve({ type: "ok" });
      }
      if (request.method === "simulator.crashes")
        return Promise.resolve({ type: "simulator.crashes", data: { crashes: [] } });
      return Promise.resolve({ type: "simulator.frame", data: SCREENSHOT });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  app = mount(TestHost, { target: document.body, props: { transport, workspace: new Workspace(), status: running() } });
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  const line = () => document.querySelector('[data-testid="simulator-saved"]');
  expect(line()?.textContent).toContain("com.example.mail data from");
  [...document.querySelectorAll("button")].find((b) => b.textContent === "Restore")?.click();
  await vi.advanceTimersByTimeAsync(0);
  flushSync();
  expect(restored).toEqual([{ device: "A", bundle: "com.example.mail", id: `${now - 60_000}-run` }]);
  // What the restore replaced is offered next, so the restore is undone the same way.
  expect(line()?.querySelector("[title]")?.getAttribute("title")).toBe("What the app held before the last Restore");
  // A copy from long ago is not offered.
  copies = [{ id: "1-run", bundle: "com.example.mail", taken_ms: 1, before_restore: false }];
  await vi.advanceTimersByTimeAsync(5000);
  flushSync();
  expect(line()).toBeNull();
});
