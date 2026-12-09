import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { agentPrefs } from "../agents/prefs.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import type { CoreEvent, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { railItems } from "./model";
import { busiest, cleanedText, computerText, diskText, row } from "./monitor";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  agentPrefs.showResources = false;
  localStorage.clear();
});

const MB = 2 ** 20;
const use = (mb: number, cpu: number) => ({ memory_bytes: mb * MB, cpu_percent: cpu, processes: 1 });

it("sums a task with its parts, puts the heaviest first and says sizes in few words", () => {
  const res = new Map([
    ["a", { session: "a", agent: use(100, 5), servers: null, browser: null }],
    ["w", { session: "w", agent: use(300, 40), servers: use(200, 10), browser: null }],
  ]);
  const disk = new Map([["w", { bytes: 340 * MB, complete: true, exact: true }]]);
  const of = (id: string) => res.get(id);
  const sizeOf = (id: string) => disk.get(id) ?? null;
  const task = row("a", ["a", "w"], of, sizeOf);
  expect(task).toEqual({ id: "a", memory: 600 * MB, cpu: 55, disk: { bytes: 340 * MB, complete: true, exact: true } });
  const idle = row("b", ["b"], of, sizeOf);
  expect(idle).toEqual({ id: "b", memory: null, cpu: null, disk: null });
  const copyOnly = { id: "c", memory: null, cpu: null, disk: { bytes: MB, complete: false } };
  expect(busiest([copyOnly, idle, task]).map((r) => r.id)).toEqual(["a", "c"]);
  expect(diskText(copyOnly.disk)).toBe("> 1 MB");
  expect(diskText({ bytes: MB, complete: true })).toBe("≤ 1 MB");
  expect(diskText({ bytes: MB, complete: true, exact: true })).toBe("1 MB");
  expect(diskText(null)).toBe("–");
  expect(
    computerText({
      memory_total_bytes: 16 * 2 ** 30,
      memory_available_bytes: 6.4 * 2 ** 30,
      cpu_percent: 35,
      swap_total_bytes: 0,
      swap_used_bytes: 0,
      simulators_bytes: 0,
      simulators: 0,
    }),
  ).toBe("9.6 of 16 GB · 35% CPU");
});

it("shows Monitor only with Resource usage on: each task's memory, CPU and copy, all copies and the shared history", async () => {
  expect(railItems("t").task.map((t) => t.id)).not.toContain("monitor");
  const listeners: ((event: CoreEvent) => void)[] = [];
  const calls: string[] = [];
  let finish = () => {};
  const copies = {
    disk: { bytes: 900 * MB, complete: true },
    stopped: 1,
    history: { bytes: 300 * MB, complete: true },
  };
  const transport: Transport = {
    call: ((request: { method: string }) => {
      if (!request.method.startsWith("orchestration.")) return new Promise(() => {});
      calls.push(request.method);
      const after = { ...copies, disk: { bytes: 100 * MB, complete: true }, stopped: 0 };
      if (calls.length === 1) return Promise.resolve({ type: "orchestration.copies", data: copies });
      return new Promise((done) => {
        finish = () => done({ type: "orchestration.copies", data: after });
      });
    }) as unknown as Transport["call"],
    onEvent: (fn: (event: CoreEvent) => void) => {
      listeners.push(fn);
      return () => {};
    },
  };
  const sessions = agentSessions(transport);
  sessions.byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Export invoices",
    status: { state: "working" },
  } as unknown as SessionInfo);
  sessions.roles.set("t1", {
    kind: "worker",
    task: "k1",
    coordinator: null,
    disk: { bytes: 340 * MB, complete: true },
  } as never);
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "monitor", scope: "project" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  expect(target.querySelector("[data-testid=side-tab-monitor]")).toBeNull();

  agentPrefs.showResources = true;
  flushSync();
  expect(target.querySelector("[data-testid=side-tab-monitor]")?.getAttribute("aria-selected")).toBe("true");
  const sample = {
    type: "resources.sample",
    data: {
      project: "p1",
      system: { memory_total_bytes: 16 * 2 ** 30, memory_available_bytes: 8 * 2 ** 30, cpu_percent: 20 },
      pressure: null,
      sessions: [{ session: "t1", agent: use(500, 30), servers: null, browser: null }],
    },
  } as CoreEvent;
  for (const fn of listeners) fn(sample);
  await Promise.resolve();
  flushSync();
  const text = (id: string) => target.querySelector(`[data-testid=${id}]`)?.textContent?.replace(/\s+/g, " ").trim();
  expect(text("monitor-computer")).toBe("This computer8.0 of 16 GB · 20% CPU");
  expect(text("monitor-row")).toBe("Export invoices500 MB30%≤ 340 MB");
  expect(text("monitor-copies")).toBe("All task copies Clean up≤ 900 MB");
  expect(text("monitor-history")).toBe("Shared git history300 MB");

  const button = target.querySelector("[data-testid=monitor-copies] button") as HTMLButtonElement;
  button.click();
  flushSync();
  // A long clean shows that it works and takes no second press.
  expect(button.textContent?.trim()).toBe("Cleaning up…");
  expect(button.disabled).toBe(true);
  finish();
  await Promise.resolve();
  await Promise.resolve();
  flushSync();
  expect(calls).toEqual(["orchestration.copies", "orchestration.clean_up"]);
  expect(target.querySelector("[data-testid=monitor-copies] button")).toBeNull();
  expect(text("monitor-cleaned")).toBe("Freed 800 MB.");
});

it("says what Clean up freed, or why nothing went", () => {
  const copies = (mb: number, stopped: number) => ({ disk: { bytes: mb * MB, complete: true }, stopped });
  expect(cleanedText(copies(6900, 1), copies(300, 1))).toBe(
    "Freed 6.4 GB. 1 stopped task keeps its copy until you keep or discard its work.",
  );
  expect(cleanedText(copies(300, 2), copies(300, 2))).toBe(
    "Nothing to free: 2 stopped tasks keep their copies until you keep or discard their work.",
  );
  expect(cleanedText(copies(300, 1), copies(0, 0))).toBe("Freed 300 MB.");
  expect(cleanedText(null, copies(0, 0))).toBe("Nothing to free.");
});

it("shows a profiled task's Monitor with its flame graph, Resource usage off; a bar shows only its calls", async () => {
  const listeners: ((event: CoreEvent) => void)[] = [];
  let profiles: unknown[] = [];
  const transport: Transport = {
    call: ((request: { method: string }) => {
      if (request.method !== "profiles.list") return new Promise(() => {});
      return Promise.resolve({ type: "profiles.list", data: { profiles } });
    }) as unknown as Transport["call"],
    onEvent: (fn: (event: CoreEvent) => void) => {
      listeners.push(fn);
      return () => {};
    },
  };
  const sessions = agentSessions(transport);
  sessions.byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Speed up export",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "monitor", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  await Promise.resolve();
  flushSync();
  expect(target.querySelector("[data-testid=side-tab-monitor]")).toBeNull();

  profiles = [
    {
      id: "ovra-run-1",
      session: "t1",
      description: "Profile the export",
      profiler: "py-spy",
      ended_ms: 1,
      stacks: [
        { frames: ["main", "slow"], weight: 90 },
        { frames: ["main", "fast"], weight: 10 },
      ],
    },
  ];
  for (const fn of listeners) fn({ type: "profiles.changed", data: { session: "t1" } } as CoreEvent);
  for (let i = 0; i < 4; i++) await Promise.resolve();
  flushSync();
  expect(target.querySelector("[data-testid=side-tab-monitor]")?.getAttribute("aria-selected")).toBe("true");
  expect(target.querySelector("[data-testid=monitor-computer]")).toBeNull();
  const names = () => [...target.querySelectorAll("[data-testid=flame-bar]")].map((b) => b.textContent);
  expect(names()).toEqual(["main", "slow", "fast"]);
  const slow = target.querySelectorAll<HTMLButtonElement>("[data-testid=flame-bar]")[1];
  expect(slow?.title).toBe("slow: 90% of the run (py-spy)");
  target.querySelectorAll<HTMLButtonElement>("[data-testid=flame-bar]")[0]?.click();
  flushSync();
  expect(names()).toEqual(["slow", "fast"]);
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Whole run")?.click();
  flushSync();
  expect(names()).toEqual(["main", "slow", "fast"]);
});
