import { flushSync, mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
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
  expect(word?.textContent).toBe("SonnetMedium");
  expect(word?.querySelector(".dim")?.textContent).toBe("Medium");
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

it("the ring says how full the context is only with the meter on, what fills it, and compacts an idle task", async () => {
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      sent.push(request);
      if (request.method === "agents.context")
        return Promise.resolve({
          type: "agents.context",
          data: {
            used: 750_000,
            window: 1_000_000,
            parts: [
              { name: "Messages", tokens: 700_000, kind: "used" },
              { name: "System prompt", tokens: 50_000, kind: "used" },
              { name: "Free space", tokens: 250_000, kind: "free" },
            ],
          },
        });
      return Promise.resolve({ type: "ok" });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const session = $state({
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
  }) as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const before = agentPrefs.contextMeter;
  agentPrefs.contextMeter = false;
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  expect(target.querySelector("[data-testid=context-ring]")).toBeNull();
  agentPrefs.contextMeter = true;
  flushSync();
  const ring = target.querySelector<HTMLButtonElement>("[data-testid=context-ring]");
  // Quiet below 70%: no number, no amber.
  expect([ring?.textContent, ring?.getAttribute("aria-label"), ring?.classList.contains("warn")]).toEqual([
    "",
    "Context 2% full",
    false,
  ]);
  session.usage = { ...session.usage, context_tokens: 750_000 };
  flushSync();
  expect([ring?.textContent, ring?.classList.contains("warn")]).toEqual(["75%", true]);
  ring?.click();
  flushSync();
  await Promise.resolve();
  flushSync();
  const menu = target.querySelector("[data-testid=context-menu]");
  expect(menu?.querySelector(".total")?.textContent).toBe("Context: 750k of 1M tokens (75%)");
  expect([...(menu?.querySelectorAll("li") ?? [])].map((li) => li.textContent)).toEqual([
    "Messages700k",
    "System prompt50k",
    "Free space250k",
  ]);
  [...(menu?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Compact now")?.click();
  await Promise.resolve();
  expect(sent.filter((r) => r.method === "agents.send").map((r) => r.params)).toEqual([
    { session: "s1", text: "/compact" },
  ]);
  agentPrefs.contextMeter = before;
  unmount(app);
  target.remove();
});

it("near a plan limit a quiet word says how much and when it resets, only with plan limits on", async () => {
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      sent.push(request);
      return Promise.resolve({
        type: "agents.plan_usage",
        data: {
          windows: [
            { name: "5 hours", used_percent: 86, resets_at_ms: new Date(2026, 11, 3, 18, 40).getTime() },
            { name: "Week", used_percent: 40 },
          ],
        },
      });
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const session = { id: "s1", project: "p1", agent: "claude", status: { state: "idle" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  const before = agentPrefs.planLimits;
  agentPrefs.planLimits = false;
  vi.useFakeTimers({ now: new Date(2026, 11, 3, 17, 0) });
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  expect(sent).toEqual([]);
  agentPrefs.planLimits = true;
  flushSync();
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
  expect(sent.map((r) => r.method)).toEqual(["agents.plan_usage"]);
  const word = target.querySelector("[data-testid=plan-word]");
  expect(word?.textContent).toBe("Limit 86% · resets 18:40");
  expect(word?.getAttribute("title")).toBe("5 hours: 86%, resets 18:40\nWeek: 40%");
  vi.useRealTimers();
  agentPrefs.planLimits = before;
  unmount(app);
});

it("names the model as it runs, as Claude's own box does, and the default in words before it ran", () => {
  const transport = { call: () => new Promise(() => {}), onEvent: () => () => {} } as unknown as Transport;
  const session = { id: "s1", project: "p1", agent: "claude", status: { state: "idle" } } as unknown as SessionInfo;
  const target = document.createElement("div");
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), session } });
  flushSync();
  const chip = target.querySelector<HTMLButtonElement>("[data-testid=task-level]");
  expect(chip?.textContent).toBe("Default model");
  unmount(app);
  const ran = mount(TestHost, {
    target,
    props: { transport, workspace: new Workspace(), session, running: "claude-opus-5-5" },
  });
  flushSync();
  expect(target.querySelector("[data-testid=task-level]")?.textContent).toBe("Opus 5.5");
  unmount(ran);
});

it("Settings says each window of the plan, or that only a running task can say", async () => {
  const answers = [
    Promise.resolve({
      type: "agents.plan_usage",
      data: {
        windows: [
          { name: "5 hours", used_percent: 42 },
          { name: "Week", used_percent: 63 },
        ],
      },
    }),
    Promise.resolve({ type: "agents.plan_usage", data: { windows: [] } }),
    Promise.reject(new Error("no task is running to ask")),
  ];
  const lines: (string | undefined)[] = [];
  for (const answer of answers) {
    answer.catch(() => {});
    const transport = { call: () => answer, onEvent: () => () => {} } as unknown as Transport;
    const target = document.createElement("div");
    const app = mount(TestHost, { target, props: { transport, workspace: new Workspace() } });
    flushSync();
    await Promise.resolve();
    await Promise.resolve();
    flushSync();
    lines.push(target.querySelector("[data-testid=plan-usage] .hint")?.textContent);
    unmount(app);
  }
  expect(lines).toEqual(["5 hours: 42% · Week: 63%", "This account has no plan limits.", "Shows while a task runs."]);
});
