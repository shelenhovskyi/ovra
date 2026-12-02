import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import { agentPrefs } from "../agents/prefs.svelte";
import type { Request, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

it("a task's word opens why and changes the whole task's level at once", async () => {
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      sent.push(request);
      if (request.method === "agents.set_level") return Promise.resolve({ type: "ok" });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const session = {
    id: "s1",
    project: "p1",
    agent: "claude",
    title: "Fix the chart",
    mode: "isolated",
    status: { state: "working" },
    model: "sonnet",
    effort: "medium",
    pick: { by: "coordinator", why: "A small change in 2 files; tests exist." },
  } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  const word = target.querySelector<HTMLButtonElement>("[data-testid=task-level]");
  expect(word?.textContent).toBe("Sonnet · medium");
  word?.click();
  flushSync();
  expect(target.querySelector("[data-testid=level-why]")?.textContent?.trim()).toBe(
    "Picked by the Coordinator: A small change in 2 files; tests exist.",
  );
  const long = [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].find((b) => b.textContent === "Long");
  expect(long?.disabled).toBe(false);
  const opus = [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].find((b) => b.textContent === "Opus");
  opus?.click();
  await Promise.resolve();
  expect(sent.filter((r) => r.method === "agents.set_level")).toEqual([
    { method: "agents.set_level", params: { session: "s1", level: { model: "opus", effort: "medium" } } },
  ]);
  const haiku = [...target.querySelectorAll<HTMLButtonElement>("[role=radio]")].find((b) => b.textContent === "Haiku");
  long?.click();
  haiku?.click();
  await Promise.resolve();
  expect(sent.at(-1)).toEqual({
    method: "agents.set_level",
    params: { session: "s1", level: { model: "haiku", effort: "medium" } },
  });
  unmount(app);
  target.remove();
});

it("another provider's task shows no word", () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const session = { id: "s1", project: "p1", agent: "gemini", status: { state: "idle" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  expect(target.querySelector("[data-testid=task-level]")).toBeNull();
  unmount(app);
});

it("says how full the context is only with usage displays on, and compacts an idle task", async () => {
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      sent.push(request);
      return Promise.resolve({ type: "ok" });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const session = {
    id: "s1",
    project: "p1",
    agent: "claude",
    title: "Fix the chart",
    mode: "isolated",
    status: { state: "idle" },
    usage: {
      input_tokens: 1,
      output_tokens: 1,
      cost_micro_usd: null,
      context_tokens: 21_407,
      context_window: 1_000_000,
    },
  } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const before = agentPrefs.showResources;
  agentPrefs.showResources = false;
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  target.querySelector<HTMLButtonElement>("[data-testid=task-level]")?.click();
  flushSync();
  expect(target.querySelector("[data-testid=level-context]")).toBeNull();
  agentPrefs.showResources = true;
  flushSync();
  const line = target.querySelector("[data-testid=level-context]");
  expect(line?.querySelector("span")?.textContent).toBe("Context: 21k of 1M tokens (2%)");
  line?.querySelector("button")?.click();
  await Promise.resolve();
  expect(sent.filter((r) => r.method === "agents.send").map((r) => r.params)).toEqual([
    { session: "s1", text: "/compact" },
  ]);
  agentPrefs.showResources = before;
  unmount(app);
  target.remove();
});

it("the default model goes unsaid: the chip is only its icon", () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const session = { id: "s1", project: "p1", agent: "claude", status: { state: "idle" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  const chip = target.querySelector<HTMLButtonElement>("[data-testid=task-level]");
  expect([chip?.textContent, chip?.getAttribute("aria-label")]).toEqual(["", "Model and effort: Default model"]);
  unmount(app);
});
