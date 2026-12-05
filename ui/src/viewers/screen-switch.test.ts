import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import type { CoreEvent, Request } from "../lib/protocol";
import type { AppScreens, ScreenMessage, ScreenOpen, Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

let cleanup: (() => void) | null = null;
beforeEach(() => {
  localStorage.clear();
  // jsdom lays nothing out; a screen opens only in a place with a size.
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(() => new DOMRect(0, 0, 400, 300));
});
afterEach(() => {
  cleanup?.();
  cleanup = null;
  vi.restoreAllMocks();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

/** A core with one .csv file, and the app's screens unless `browser`. */
function show(options: { browser?: boolean; unreadable?: boolean } = {}) {
  const calls: string[] = [];
  const opened: ScreenOpen[] = [];
  const closed: number[] = [];
  const events = new Set<(event: CoreEvent) => void>();
  const messages = new Set<(message: ScreenMessage) => void>();
  let offered = [{ ext: "acme.csv-table", title: "Table" }];
  const screens: AppScreens = {
    open: (screen) => {
      opened.push(screen);
      return Promise.resolve(opened.length);
    },
    place: () => Promise.resolve(),
    close: (n) => {
      closed.push(n);
      return Promise.resolve();
    },
    onMessage: (listener) => {
      messages.add(listener);
      return () => messages.delete(listener);
    },
  };
  const transport: Transport = {
    call: ((request: Request) => {
      calls.push(request.method);
      if (request.method === "ext.viewers") return Promise.resolve({ type: "ext.viewers", data: offered });
      if (request.method === "fs.read_file" && options.unreadable) return Promise.reject(new Error("gone"));
      if (request.method === "fs.read_file") {
        const body = { kind: "text", text: "a,b\n1,2\n" };
        return Promise.resolve({ type: "fs.file", data: { path: request.params.path, size: 8, mtime_ms: 1, body } });
      }
      return Promise.reject(new Error(`unexpected ${request.method}`));
    }) as Transport["call"],
    onEvent: (listener) => {
      events.add(listener);
      return () => events.delete(listener);
    },
    ...(options.browser ? {} : { screens }),
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openFile("data/a.csv");
  const target = document.createElement("div");
  document.body.replaceChildren(target);
  const host = mount(TestHost, { target, props: { transport, workspace } });
  cleanup = () => unmount(host);
  const switchLabels = () =>
    [...target.querySelectorAll<HTMLButtonElement>("[aria-label='Show as'] button")].map(
      (b) => `${b.textContent}${b.getAttribute("aria-checked") === "true" ? "*" : ""}`,
    );
  const press = (title: string) =>
    [...target.querySelectorAll<HTMLButtonElement>("[aria-label='Show as'] button")]
      .find((b) => b.textContent === title)
      ?.click();
  const offer = (next: typeof offered) => {
    offered = next;
    for (const listener of events) listener({ type: "ext.changed" });
  };
  const send = (message: ScreenMessage) => {
    for (const listener of messages) listener(message);
  };
  return { target, calls, opened, closed, switchLabels, press, offer, send };
}

it("shows a file an extension offers a screen for in it, with a switch to Text kept per type", async () => {
  const t = show();
  await settle();
  expect(t.switchLabels()).toEqual(["Table*", "Text"]);
  expect(t.opened.map((o) => [o.path, o.ext, o.text])).toEqual([["data/a.csv", "acme.csv-table", null]]);
  expect(t.target.querySelector("[data-testid=text-view]")).toBeNull();
  t.press("Text");
  await settle();
  expect(t.switchLabels()).toEqual(["Table", "Text*"]);
  expect(t.closed).toEqual([1]);
  expect(t.target.querySelector("[data-testid=text-view]")).not.toBeNull();
  expect(JSON.parse(localStorage.getItem("ovra.screen-choice") ?? "{}")).toEqual({ ".csv": "text" });
  t.press("Table");
  await settle();
  expect(t.opened).toHaveLength(2);
});

it("falls back to Text when the extension goes off or the app closes the screen", async () => {
  const t = show();
  await settle();
  t.send({ n: 1, closed: true });
  await settle();
  expect(t.switchLabels()).toEqual([]);
  expect(t.target.querySelector("[data-testid=text-view]")).not.toBeNull();
  t.offer([{ ext: "acme.csv-table", title: "Table" }]);
  await settle();
  expect(t.switchLabels()).toEqual(["Table*", "Text"]);
  t.offer([]);
  await settle();
  expect(t.switchLabels()).toEqual([]);
  expect(t.closed).toEqual([2]);
});

it("shows text and never asks for screens where the app cannot show them", async () => {
  const t = show({ browser: true });
  await settle();
  expect(t.calls).not.toContain("ext.viewers");
  expect(t.switchLabels()).toEqual([]);
  expect(t.target.querySelector("[data-testid=text-view]")).not.toBeNull();
});

it("offers the switch only where a screen can show the file", async () => {
  const t = show({ unreadable: true });
  await settle();
  expect(t.calls).toContain("ext.viewers");
  expect(t.switchLabels()).toEqual([]);
  expect(t.opened).toEqual([]);
});
