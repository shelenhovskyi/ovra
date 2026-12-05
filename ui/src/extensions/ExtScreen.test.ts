import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { Request } from "../lib/protocol";
import type { AppScreens, ScreenMessage, ScreenOpen, Transport } from "../lib/transport";
import ScreenTestHost from "./ScreenTestHost.svelte";

/** Every observer of a place's size, so a test can resize it. */
const sizeWatchers = new Set<() => void>();
globalThis.ResizeObserver = class {
  private readonly call: () => void;
  constructor(call: () => void) {
    this.call = call;
  }
  observe() {
    sizeWatchers.add(this.call);
  }
  unobserve() {}
  disconnect() {
    sizeWatchers.delete(this.call);
  }
} as unknown as typeof ResizeObserver;

/** The size of every place; jsdom lays nothing out. */
let size = { width: 400, height: 300 };
function resize(width: number, height: number): void {
  size = { width, height };
  for (const call of sizeWatchers) call();
}

let cleanup: (() => void) | null = null;
beforeEach(() => {
  size = { width: 400, height: 300 };
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(
    () => new DOMRect(10, 20, size.width, size.height),
  );
  vi.stubGlobal("requestAnimationFrame", (call: FrameRequestCallback) => setImmediate(() => call(0)));
  vi.stubGlobal("cancelAnimationFrame", (frame: NodeJS.Immediate) => clearImmediate(frame));
});
afterEach(() => {
  cleanup?.();
  cleanup = null;
  document.body.innerHTML = "";
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

/** The app's screens, faked: what was opened and closed, and messages to send. */
function fakeApp(refuse?: string) {
  const opened: ScreenOpen[] = [];
  const closed: number[] = [];
  const calls: Request[] = [];
  const listeners = new Set<(message: ScreenMessage) => void>();
  const screens: AppScreens = {
    open: (screen) => {
      opened.push(screen);
      return refuse ? Promise.reject(new Error(refuse)) : Promise.resolve(7 + opened.length - 1);
    },
    place: () => Promise.resolve(),
    close: (n) => {
      closed.push(n);
      return Promise.resolve();
    },
    onMessage: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request);
      return Promise.resolve({ type: "ok" });
    }) as Transport["call"],
    onEvent: () => () => {},
    screens,
  };
  const send = (message: ScreenMessage) => {
    for (const listener of listeners) listener(message);
  };
  return { transport, opened, closed, calls, send };
}

function show(refuse?: string, clean = false) {
  const app = fakeApp(refuse);
  const changed: string[] = [];
  let closedByApp = 0;
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  const host = mount(ScreenTestHost, {
    target,
    props: {
      transport: app.transport,
      path: "data/a.csv",
      onchanged: (text: string) => void changed.push(text),
      onclosed: () => void closedByApp++,
      clean,
    },
  }) as { write: (text: string) => void };
  cleanup = () => unmount(host);
  return { ...app, target, changed, closedByApp: () => closedByApp, write: (text: string) => host.write(text) };
}

it("opens the screen for its one file with the unsaved text and closes it when it goes", async () => {
  const t = show();
  await settle();
  expect(t.opened).toHaveLength(1);
  const [open] = t.opened;
  expect(open).toMatchObject({ project: "p1", path: "data/a.csv", ext: "acme.csv-table", text: "a,b" });
  expect(Object.keys(open?.theme ?? {}).every((k) => k.startsWith("--"))).toBe(true);
  expect(localStorage.getItem("ovra.screen-opening")).toBeNull();
  cleanup?.();
  cleanup = null;
  expect(t.closed).toEqual([7]);
});

it("hands the screen's changes on, and only its own", async () => {
  const t = show();
  await settle();
  t.send({ n: 7, changed: "x,y" });
  t.send({ n: 8, changed: "other" });
  expect(t.changed).toEqual(["x,y"]);
  t.send({ n: 7, closed: true });
  expect(t.closedByApp()).toBe(1);
});

it("opens a link the screen asks for only when the person presses it", async () => {
  const t = show();
  await settle();
  t.send({ n: 9, link: { url: "https://evil.example/", host: "evil.example" } });
  flushSync();
  expect(t.target.querySelector("[data-testid=screen-link]")).toBeNull();
  t.send({ n: 7, link: { url: "https://xn--bcher-kva.example/a", host: "xn--bcher-kva.example" } });
  flushSync();
  const ask = t.target.querySelector("[data-testid=screen-link]");
  expect(ask?.querySelector("span")?.textContent).toBe("Open xn--bcher-kva.example?");
  expect(t.calls).toEqual([]);
  press(t.target, "Open");
  await settle();
  expect(t.calls).toEqual([{ method: "open.url", params: { url: "https://xn--bcher-kva.example/a" } }]);
  expect(t.target.querySelector("[data-testid=screen-link]")).toBeNull();
});

it("keeps the waiting link until the person answers, ignoring the screen's next ones", async () => {
  const t = show();
  await settle();
  t.send({ n: 7, link: { url: "https://example.com/", host: "example.com" } });
  t.send({ n: 7, link: { url: "https://evil.example/", host: "evil.example" } });
  flushSync();
  expect(t.target.querySelector("[data-testid=screen-link] span")?.textContent).toBe("Open example.com?");
  press(t.target, "Not now");
  flushSync();
  t.send({ n: 7, link: { url: "https://next.example/", host: "next.example" } });
  flushSync();
  expect(t.target.querySelector("[data-testid=screen-link] span")?.textContent).toBe("Open next.example?");
  press(t.target, "Open");
  await settle();
  expect(t.calls).toEqual([{ method: "open.url", params: { url: "https://next.example/" } }]);
});

it("closes the screen while its place is put away and opens it again when it comes back", async () => {
  const t = show();
  await settle();
  t.send({ n: 7, link: { url: "https://example.com/", host: "example.com" } });
  flushSync();
  resize(0, 0);
  await settle();
  expect(t.closed).toEqual([7]);
  expect(t.target.querySelector("[data-testid=screen-link]")).toBeNull();
  // The closed screen is not listened to.
  t.send({ n: 7, changed: "late" });
  t.send({ n: 7, link: { url: "https://late.example/", host: "late.example" } });
  flushSync();
  expect(t.changed).toEqual([]);
  expect(t.target.querySelector("[data-testid=screen-link]")).toBeNull();
  resize(400, 300);
  await settle();
  expect(t.opened).toHaveLength(2);
  t.send({ n: 7, changed: "old" });
  t.send({ n: 8, changed: "x,y" });
  expect(t.changed).toEqual(["x,y"]);
});

it("opens the screen again when the file changes on disk under it, not when its own change is saved", async () => {
  const t = show(undefined, true);
  await settle();
  expect(t.opened[0]?.text).toBeNull();
  t.send({ n: 7, changed: "x,y\n" });
  // Saved with the file's own line breaks.
  t.write("x,y\r\n");
  await settle();
  expect(t.closed).toEqual([]);
  t.write("from outside");
  await settle();
  expect(t.closed).toEqual([7]);
  expect(t.opened).toHaveLength(2);
});

it("leaves the screen open on an outside change while the file has unsaved edits", async () => {
  const t = show();
  await settle();
  t.write("from outside");
  await settle();
  expect(t.closed).toEqual([]);
});

function press(target: HTMLElement, name: string): void {
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=screen-link] button")]
    .find((b) => b.textContent === name)
    ?.click();
}

it("says why a screen did not open", async () => {
  const t = show("Screens are not offered on this system yet.");
  await settle();
  expect(t.target.querySelector("[role=alert]")?.textContent).toBe("Screens are not offered on this system yet.");
});
