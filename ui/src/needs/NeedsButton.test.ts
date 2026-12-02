import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { ARM_MS } from "../approvals/queue.svelte";
import { announced, spoke } from "../kit/announce.svelte";
import type { ReviewItem } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  vi.useFakeTimers();
  // Sessions other tests closed in this shared module stay closed in storage.
  localStorage.clear();
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  vi.useRealTimers();
});

async function settle(ms = 0) {
  flushSync();
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

const words = (element: Element | null | undefined) => element?.textContent?.replace(/\s+/g, " ").trim();

it("counts what waits, answers an approval in its row without moving a row, and opens a task's sheet", async () => {
  const core = new FakeAgentCore();
  // Its agent reported it runs without a sandbox: the row carries the access chip's mark.
  core.addSession("p1", "Fix the typo", { state: "waiting_for_approval" }).sandbox_reported = true;
  core.addSession("p1", "Upgrade sqlx", { state: "idle" });
  core.reviews = [
    {
      id: "r2",
      project: "p1",
      session: "s2",
      state: "open",
      ready_ms: Date.now() - 12 * 60_000,
      files: [{ path: "a.rs", by: "agent" }],
      git_changes: [],
    } as unknown as ReviewItem,
  ];
  const workspace = new Workspace();
  const closed = vi.fn();
  app = mount(TestHost, { target, props: { transport: core, workspace, onclosed: closed } });
  // The shell shows the project's sessions, as the board does.
  void agentSessions(core).show("p1");
  await settle();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  expect(words(button)).toBe("Needs you · 2");

  button?.click();
  await settle(ARM_MS);
  const rows = () => [...target.querySelectorAll<HTMLElement>("[data-testid=needs-row]")];
  expect(rows().map((r) => words(r.querySelector("button")))).toEqual([
    "Wants approval Fix the typo",
    "Ready for review Upgrade sqlx 1 changed file",
  ]);

  await settle(1000);
  const before = announced.count;
  rows()[0]?.querySelector<HTMLButtonElement>("[data-testid=approval-box] button.primary")?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([{ id: "q1", decision: "allow" }]);
  // The row stays, says it was answered, and keeps its box with the result; the count drops.
  expect(rows()).toHaveLength(2);
  expect(rows()[0]?.dataset.settled).toBe("true");
  expect(words(rows()[0])).toContain("Answered");
  expect(words(rows()[0])).toContain("Allowed once.");
  expect(words(button)).toBe("Needs you · 1");
  // A count that drops is the person's own answer, which says its result: not read out again.
  await settle(1000);
  expect(announced.count).toBe(before);

  rows()[1]?.querySelector<HTMLButtonElement>("button")?.click();
  await settle();
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s2", tab: "review" });
  expect(target.querySelector("[data-testid=needs-list]")).toBeNull();
  expect(closed).toHaveBeenCalledOnce();
});

it("names the part beside its task, so a split task's rows tell its parts apart", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Write the notes", { state: "idle" });
  const docs = core.addSession("p1", "docs", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [{ session: docs.id, name: "docs", branch: "ovra/docs", worktree: "/w/docs", kept: null }],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.reviews = [
    {
      id: "r1",
      project: "p1",
      session: docs.id,
      state: "open",
      ready_ms: Date.now(),
      files: [{ path: "a.rs", by: "agent" }],
      git_changes: [],
    } as unknown as ReviewItem,
  ];
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  void agentSessions(core).show("p1");
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=needs-button]")?.click();
  await settle(ARM_MS);
  expect(words(target.querySelector("[data-testid=needs-row] button"))).toContain("Write the notes · docs");
});

it("rolls the count and warms the button once something new waits, never while the project loads", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "idle" });
  core.ask({ id: "q0", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void agentSessions(core).show("p1");
  await settle();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  expect(words(button)).toBe("Needs you · 1");
  // What was already there when the window opened is no news.
  expect(button?.querySelector(".n.rolled")).toBeNull();
  expect(button?.querySelector(".glow")).toBeNull();

  await settle(1000);
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  await settle();
  expect(words(button)).toBe("Needs you · 2");
  expect(button?.querySelector(".n.rolled.rose")).not.toBeNull();
  expect(button?.querySelectorAll(".glow")).toHaveLength(1);
});

it("reads out a count that grows, unless the news was just said", async () => {
  // Long after anything other tests said.
  vi.setSystemTime(Date.now() + 3_600_000);
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "working" });
  app = mount(TestHost, {
    target,
    props: { transport: core, workspace: new Workspace() },
  });
  void agentSessions(core).show("p1");
  await settle();
  const ask = (id: string) =>
    core.ask({
      id,
      session: "s1",
      project: "p1",
      tool: "Bash",
      input: { command: "ls" },
      title: null,
    });
  ask("q1");
  await settle(1000);
  expect(words(target.querySelector(".announcer"))).toBe("Needs you: 1.");
  // A toast said the request a moment ago: the count does not say it again.
  ask("q2");
  await settle();
  spoke();
  await settle(1000);
  expect(words(target.querySelector(".announcer"))).toBe("Needs you: 1.");
});
