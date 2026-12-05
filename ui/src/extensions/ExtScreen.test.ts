import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Request } from "../lib/protocol";
import type { AppScreens, ScreenMessage, ScreenOpen, Transport } from "../lib/transport";
import ScreenTestHost from "./ScreenTestHost.svelte";

globalThis.ResizeObserver ??= class {
  observe() {}
  unobserve() {}
  disconnect() {}
};

let cleanup: (() => void) | null = null;
afterEach(() => {
  cleanup?.();
  cleanup = null;
  document.body.innerHTML = "";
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
      return refuse ? Promise.reject(new Error(refuse)) : Promise.resolve(7);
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

function show(refuse?: string) {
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
    },
  });
  cleanup = () => unmount(host);
  return { ...app, target, changed, closedByApp: () => closedByApp };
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
  t.send({ n: 7, link: { url: "https://example.com/", host: "example.com" } });
  flushSync();
  expect(t.target.querySelector("[data-testid=screen-link] span")?.textContent).toBe("Open example.com?");
  [...(t.target.querySelectorAll<HTMLButtonElement>("[data-testid=screen-link] button") ?? [])]
    .find((b) => b.textContent === "Open")
    ?.click();
  await settle();
  expect(t.calls).toEqual([{ method: "open.url", params: { url: "https://example.com/" } }]);
  expect(t.target.querySelector("[data-testid=screen-link]")).toBeNull();
});

it("says why a screen did not open", async () => {
  const t = show("Screens are not offered on this system yet.");
  await settle();
  expect(t.target.querySelector("[role=alert]")?.textContent).toBe("Screens are not offered on this system yet.");
});
