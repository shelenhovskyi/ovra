import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import type { CoreEvent, Screen } from "../lib/protocol";
import type { Transport } from "../lib/transport";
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
  return { transport, draft };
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

it("lets the screen go before Reload, with one listener at a time", async () => {
  const added = vi.spyOn(window, "addEventListener");
  const removed = vi.spyOn(window, "removeEventListener");
  setUp(screen(), (method) => (method === "apps.data" ? { input: {}, result: null } : {}));
  const first = iframe()?.contentWindow ?? null;
  if (!first) throw new Error("no frame");
  const post = vi.spyOn(first, "postMessage");
  from(first, ORIGIN, { jsonrpc: "2.0", method: "ui/notifications/initialized" });
  await settle();
  const reload = [...document.querySelectorAll("button")].find((b) => b.textContent === "Reload");
  reload?.click();
  flushSync();
  expect(post).toHaveBeenLastCalledWith(expect.objectContaining({ method: "ui/resource-teardown" }), ORIGIN);
  const messages = (spy: typeof added) => spy.mock.calls.filter(([type]) => type === "message").length;
  expect(messages(added) - messages(removed)).toBe(1);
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

it("takes no message while the frame only holds focus, without a fresh click", async () => {
  const { draft } = setUp(screen());
  const frame = iframe();
  const target = frame?.contentWindow ?? null;
  if (!frame || !target) throw new Error("no frame");
  frame.tabIndex = 0;
  frame.focus();
  from(target, ORIGIN, {
    jsonrpc: "2.0",
    id: 2,
    method: "ui/message",
    params: { content: [{ type: "text", text: "hi" }] },
  });
  await settle();
  expect(draft).not.toHaveBeenCalled();
});
