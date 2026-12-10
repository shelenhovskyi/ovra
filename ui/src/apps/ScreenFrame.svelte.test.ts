import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { CoreEvent, Screen } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { TEARDOWN_WAIT_MS } from "./bridge";
import { screens } from "./screens.svelte";
import TestFrame from "./TestFrame.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

const ORIGIN = "http://localhost:4100";

function screen(over: Partial<Screen> = {}): Screen {
  return {
    id: "1",
    session: "s1",
    tool_use_id: "toolu_1",
    server: "docs",
    tool: "chart",
    url: `${ORIGIN}/tok`,
    ask_first: false,
    hosts: ["https://api.example.com"],
    closed: false,
    ...over,
  };
}

/** A transport with one screen; every call answers as `answer` says. */
function setUp(shown: Screen, answer: (method: string) => unknown = () => ({})) {
  let tell: (event: CoreEvent) => void = () => {};
  const transport = {
    onEvent: (listener: (event: CoreEvent) => void) => {
      tell = listener;
      return () => {};
    },
    call: vi.fn(async ({ method }: { method: string }) => ({ data: answer(method) })),
  } as unknown as Transport;
  // The store learns of the screen as the core would tell it.
  screens(transport);
  tell({ type: "apps.shown", data: shown });
  const draft = vi.fn(() => true);
  app = mount(TestFrame, { target: document.body, props: { transport, screen: shown, draft } });
  flushSync();
  return { transport, draft, tell };
}

const iframe = () => document.querySelector("iframe");

function from(source: Window | null, origin: string, data: unknown): void {
  window.dispatchEvent(new MessageEvent("message", { source, origin, data }));
}

async function settle(): Promise<void> {
  for (let i = 0; i < 5; i += 1) await Promise.resolve();
}

it("hears only its frame's window at its origin and posts only to that origin", async () => {
  setUp(screen());
  const target = iframe()?.contentWindow ?? null;
  expect(target).not.toBeNull();
  if (!target) return;
  const post = vi.spyOn(target, "postMessage");
  const ping = { jsonrpc: "2.0", id: 1, method: "ping" };
  from(window, ORIGIN, ping);
  from(target, "http://localhost:9999", ping);
  await settle();
  expect(post).not.toHaveBeenCalled();
  from(target, ORIGIN, ping);
  await settle();
  expect(post).toHaveBeenCalledWith({ jsonrpc: "2.0", id: 1, result: {} }, ORIGIN);
});

it("where the network is limited, runs nothing until Show screen", () => {
  setUp(screen({ ask_first: true }));
  expect(iframe()).toBeNull();
  const press = [...document.querySelectorAll("button")].find((b) => b.textContent === "Show screen");
  expect(press?.title).toContain("https://api.example.com");
  press?.click();
  flushSync();
  expect(iframe()).not.toBeNull();
});

const button = (text: string) => [...document.querySelectorAll("button")].find((b) => b.textContent === text);
const data = (method: string) => (method === "apps.data" ? { input: {}, result: null } : {});

it("lets the screen go before Reload: the frame stays until it answered, with one listener at a time", async () => {
  const added = vi.spyOn(window, "addEventListener");
  const removed = vi.spyOn(window, "removeEventListener");
  setUp(screen(), data);
  const first = iframe();
  const target = first?.contentWindow ?? null;
  if (!first || !target) throw new Error("no frame");
  const post = vi.spyOn(target, "postMessage");
  from(target, ORIGIN, { jsonrpc: "2.0", method: "ui/notifications/initialized" });
  await settle();
  button("Reload")?.click();
  flushSync();
  expect(post).toHaveBeenLastCalledWith(expect.objectContaining({ method: "ui/resource-teardown" }), ORIGIN);
  expect(iframe()).toBe(first);
  from(target, ORIGIN, { jsonrpc: "2.0", id: "ovra-teardown", result: {} });
  await settle();
  flushSync();
  expect(iframe()).not.toBe(first);
  const messages = (spy: typeof added) => spy.mock.calls.filter(([type]) => type === "message").length;
  expect(messages(added) - messages(removed)).toBe(1);
});

it("hides the screen once it let go, or after a moment if it does not answer", async () => {
  vi.useFakeTimers();
  try {
    setUp(screen(), data);
    const target = iframe()?.contentWindow ?? null;
    if (!target) throw new Error("no frame");
    const post = vi.spyOn(target, "postMessage");
    from(target, ORIGIN, { jsonrpc: "2.0", method: "ui/notifications/initialized" });
    await settle();
    button("Hide screen")?.click();
    flushSync();
    expect(post).toHaveBeenLastCalledWith(expect.objectContaining({ method: "ui/resource-teardown" }), ORIGIN);
    expect(iframe()).not.toBeNull();
    await vi.advanceTimersByTimeAsync(TEARDOWN_WAIT_MS);
    flushSync();
    expect(iframe()).toBeNull();
    expect(button("Show screen")).toBeDefined();
  } finally {
    vi.useRealTimers();
  }
});

it("keeps a live screen when its session ends, says Closed and drops Reload", async () => {
  const { tell } = setUp(screen(), data);
  const first = iframe();
  const target = first?.contentWindow ?? null;
  if (!first || !target) throw new Error("no frame");
  const post = vi.spyOn(target, "postMessage");
  from(target, ORIGIN, { jsonrpc: "2.0", method: "ui/notifications/initialized" });
  await settle();
  post.mockClear();
  tell({ type: "apps.closed", data: { session: "s1" } });
  flushSync();
  await settle();
  expect(iframe()).toBe(first);
  expect(post).not.toHaveBeenCalled();
  expect(document.body.textContent).toContain("Closed");
  expect(button("Reload")).toBeUndefined();
});

it("removes a frame that loads a page other than its own", () => {
  setUp(screen());
  const frame = iframe();
  frame?.dispatchEvent(new Event("load"));
  flushSync();
  expect(iframe()).not.toBeNull();
  frame?.dispatchEvent(new Event("load"));
  flushSync();
  expect(iframe()).toBeNull();
  expect(document.body.textContent).toContain("The screen left its page.");
});

it.each([
  { focus: true, active: true, drafted: true },
  { focus: false, active: true, drafted: false },
  { focus: true, active: false, drafted: false },
])("takes a message only right after a click in the screen: %o", async ({ focus, active, drafted }) => {
  vi.stubGlobal("navigator", { ...navigator, userActivation: { isActive: active, hasBeenActive: active } });
  try {
    const { draft } = setUp(screen());
    const frame = iframe();
    const target = frame?.contentWindow ?? null;
    if (!frame || !target) throw new Error("no frame");
    if (focus) {
      frame.tabIndex = 0;
      frame.focus();
    }
    from(target, ORIGIN, {
      jsonrpc: "2.0",
      id: 2,
      method: "ui/message",
      params: { content: [{ type: "text", text: "hi" }] },
    });
    await settle();
    if (drafted) expect(draft).toHaveBeenCalledWith("From docs: hi");
    else expect(draft).not.toHaveBeenCalled();
  } finally {
    vi.unstubAllGlobals();
  }
});
