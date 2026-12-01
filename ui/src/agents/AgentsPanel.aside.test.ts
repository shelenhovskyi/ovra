import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { FakeAgentCore } from "./fake-core";
import TestHost from "./TestHost.svelte";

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
  localStorage.clear();
});

async function settle() {
  flushSync();
  await new Promise((resolve) => setImmediate(resolve));
  flushSync();
}

async function open(core: FakeAgentCore) {
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target.querySelector<HTMLButtonElement>(".sessions .row-button")?.click();
  await settle();
}

const button = (name: string) =>
  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === name);
const reply = () => target.querySelector<HTMLTextAreaElement>("#agent-reply");
const answers = () => [...target.querySelectorAll("[data-testid=side-answer]")].map((a) => a.textContent?.trim());

function type(text: string) {
  const box = reply();
  if (!box) throw new Error("no reply box");
  box.value = text;
  box.dispatchEvent(new Event("input"));
  flushSync();
}

it("answers a /btw question beside the running turn, then forgets it on Close", async () => {
  const core = new FakeAgentCore();
  let answer: (text: string) => void = () => undefined;
  core.asideAnswer = () => new Promise((resolve) => (answer = resolve));
  core.addSession("p1", "Fix it", { state: "working" });
  await open(core);

  type("/btw which file now?");
  expect(button("Ask now")?.disabled).toBe(false);
  button("Ask now")?.click();
  await settle();
  expect(core.sent("agents.aside").map((c) => c.params)).toEqual([{ session: "s1", question: "which file now?" }]);
  expect(core.sent("agents.queue")).toEqual([]);
  expect(reply()?.value).toBe("");
  expect(answers()[0]).toContain("Answering");
  // One at a time, by Enter too: the question stays in the box.
  type("/btw and then?");
  expect(button("Ask now")?.disabled).toBe(true);
  reply()?.dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("agents.aside")).toHaveLength(1);
  expect(reply()?.value).toBe("/btw and then?");

  answer("**src/a.ts**");
  await settle();
  expect(answers()[0]).toContain("src/a.ts");
  expect(target.querySelector("[data-testid=side-answer] strong")?.textContent).toBe("src/a.ts");
  button("Close")?.click();
  await settle();
  expect(answers()).toEqual([]);
});

it("shows why a side question failed, and sends /btw as text once the agent is idle", async () => {
  const core = new FakeAgentCore();
  core.asideAnswer = () => Promise.reject(new Error("the task is not running"));
  core.addSession("p1", "Fix it", { state: "waiting_for_approval" });
  await open(core);
  type("/btw why?");
  button("Ask now")?.click();
  await settle();
  expect(target.querySelector("[data-testid=side-answer] [role=alert]")?.textContent).toBe("the task is not running");

  core.status("s1", { state: "idle" });
  await settle();
  type("/btw why?");
  expect(button("Ask now")).toBeUndefined();
  button("Send")?.click();
  await settle();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual(["/btw why?"]);
});

it("offers no /btw for an agent that cannot branch its conversation", async () => {
  const core = new FakeAgentCore();
  const [claude] = core.providers;
  if (claude) claude.capabilities.fork = false;
  core.addSession("p1", "Fix it", { state: "working" });
  await open(core);
  type("/btw why?");
  expect(button("Ask now")).toBeUndefined();
  expect(button("Send after this step")).toBeDefined();
});
