import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { ARM_MS } from "../approvals/queue.svelte";
import { announced, spoke } from "../kit/announce.svelte";
import type { ReviewItem } from "../lib/protocol";
import { lookQueue } from "../review/look-queue.svelte";
import { layout } from "../shell/layout.svelte";
import { openProjects, resetOpenProjects } from "../shell/open-projects.svelte";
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
  resetOpenProjects();
  layout.reset();
});

async function settle(ms = 0) {
  flushSync();
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

const words = (element: Element | null | undefined) => element?.textContent?.replace(/\s+/g, " ").trim();

it("counts what waits, answers an approval in its one-line row, which then leaves, and opens a task's sheet", async () => {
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
  // The task's name first, what it asks or its state under it, with Deny and Allow right there.
  expect(rows().map((r) => words(r))).toEqual(["Fix the typo Run npm test Deny Allow"]);
  // Work that waits for Keep is under To look at, first, with Look (owner, 2026-12-08).
  const looks = () => [...target.querySelectorAll<HTMLElement>("[data-testid=needs-look-row]")];
  expect(looks().map((r) => words(r))).toEqual(["Upgrade sqlx Waits for you Look"]);

  await settle(1000);
  const before = announced.count;
  const allow = [...(rows()[0]?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => words(b) === "Allow");
  allow?.focus();
  allow?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([{ id: "q1", decision: "allow" }]);
  // The answered row leaves the list at once, and the count drops with it.
  expect(rows()).toHaveLength(0);
  // Focus stays in the menu, on what is left in it, not on the page (round 13, KEY-3).
  await settle(20);
  expect(words(document.activeElement as HTMLElement)).toBe("Upgrade sqlx Waits for you");
  expect(words(button)).toBe("Needs you · 1");
  // A count that drops is the person's own answer: not read out again.
  await settle(1000);
  expect(announced.count).toBe(before);

  looks()[0]?.querySelector<HTMLButtonElement>("button")?.click();
  await settle();
  // Look opens the Look window on the task, over the window.
  expect(lookQueue(core).looking).toEqual({ order: ["s2"], at: 0 });
  expect(target.querySelector("[data-testid=needs-list]")).toBeNull();
  expect(closed).toHaveBeenCalledOnce();
});

it("lists each request of a task under its name, answered one by one with Deny or Allow", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Set up the client CRM module", { state: "idle" });
  const docs = core.addSession("p1", "docs", { state: "waiting_for_approval" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [{ session: docs.id, name: "docs", branch: "ovra/docs", worktree: "/w/docs", kept: null }],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  void agentSessions(core).show("p1");
  await settle();
  for (const [id, session, command] of [
    ["q1", lead.id, "npm test"],
    ["q2", docs.id, "ls"],
  ] as const)
    core.ask({ id, session, project: "p1", tool: "Bash", input: { command }, title: null });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  expect(words(button)).toBe("Needs you · 1");
  button?.click();
  await settle(ARM_MS);
  const rows = () => [...target.querySelectorAll<HTMLElement>("[data-testid=needs-row]")];
  const asks = () => [...target.querySelectorAll<HTMLElement>("[data-testid=needs-ask]")];
  // The task's whole name, no word or count: each request says what it asks, the part's name first.
  expect(words(rows()[0]?.querySelector("button"))).toBe("Set up the client CRM module");
  expect(asks().map((r) => words(r))).toEqual(["Run npm test Deny Allow", "docs Run ls Deny Allow"]);
  const press = (row: HTMLElement | undefined, label: string) =>
    [...(row?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => words(b) === label)?.click();

  press(asks()[1], "Deny");
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([{ id: "q2", decision: "deny" }]);
  // The one left sits in its task's line, as a task's one approval does.
  expect(asks()).toHaveLength(0);
  expect(rows().map((r) => words(r))).toEqual(["Set up the client CRM module Run npm test Deny Allow"]);
  press(rows()[0], "Allow");
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toContainEqual({ id: "q1", decision: "allow" });
  expect(rows()).toHaveLength(0);
});

it("answers a task's question with an option right in the menu, and its row opens the task at the question", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Release notes", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const question = (id: string, text: string, options: string[]) => ({
    id,
    author: { kind: "coordinator" as const },
    body: { kind: "question" as const, to: { kind: "person" as const }, text, options, recommended: 0 },
  });
  core.boards.set("t1", [
    question("b1", "Dark screenshots too?", ["Light only", "Light and dark"]),
    question("b2", "Ship today?", ["Yes", "No"]),
    // Settings to look over are answered in the task: no choices in the menu.
    {
      id: "b3",
      author: { kind: "coordinator" as const },
      body: {
        kind: "question" as const,
        to: { kind: "person" as const },
        text: "Allow the network?",
        settings: [{ key: "agent_limit" as const, limit: 4 }],
      },
    },
  ]);
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void agentSessions(core).show("p1");
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=needs-button]")?.click();
  await settle(ARM_MS);
  const asks = () => [...target.querySelectorAll<HTMLElement>("[data-testid=needs-ask]")];
  // Each question with choices under the task's name, with its options and Reply; the settings one is counted.
  expect(asks().map((r) => words(r))).toEqual([
    "Asks: Dark screenshots too? Light only, suggestedLight and dark Skip Reply",
    "Asks: Ship today? Yes, suggestedNo Skip Reply",
  ]);
  expect(words(target.querySelector("[data-testid=needs-row] button.open"))).toContain("1 question");
  [...(asks()[0]?.querySelectorAll<HTMLButtonElement>("button") ?? [])]
    .find((b) => words(b) === "Light and dark")
    ?.click();
  await settle();
  expect(core.sent("board.answer").map((c) => c.params)).toEqual([
    { task: "t1", question: "b1", text: "Light and dark" },
  ]);
  expect(asks().map((r) => words(r))).toEqual(["Asks: Ship today? Yes, suggestedNo Skip Reply"]);
  // Skip takes it off at once, with Undo at the list's top; nothing goes before the Undo time is over.
  [...(asks()[0]?.querySelectorAll<HTMLButtonElement>("button") ?? [])].find((b) => words(b) === "Skip")?.click();
  await settle();
  expect(asks()).toHaveLength(0);
  expect(words(target.querySelector(".skipped"))).toBe("Skipped “Ship today?”. Undo");
  expect(core.sent("board.answer")).toHaveLength(1);
  target.querySelector<HTMLButtonElement>("[data-testid=needs-unskip]")?.click();
  await settle();
  expect(asks()).toHaveLength(1);
  // The row opens the task on its conversation and focuses what waits there, as its sheet draws it.
  const card = document.createElement("div");
  card.tabIndex = -1;
  card.dataset.need = "question:t1:b2";
  document.body.append(card);
  target.querySelector<HTMLButtonElement>("[data-testid=needs-row] button.open")?.click();
  await settle();
  expect(workspace.place.sheet).toEqual({ kind: "task", session: lead.id, tab: "conversation" });
  expect(document.activeElement).toBe(card);
  card.remove();
});

it("lists a part's work to look at by its task's name", async () => {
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
  // Its work is to look at, by the task's name.
  expect(words(target.querySelector("[data-testid=needs-look-row] button"))).toContain("Write the notes");
});

it("names a failed task of one agent by its title, not by its part's name", async () => {
  const core = new FakeAgentCore();
  const solo = core.addSession("p1", "Broken build", { state: "failed", message: "API Error: 529 Overloaded" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: null,
    workers: [{ session: solo.id, name: "agent", branch: "ovra/agent", worktree: "/w/agent", kept: null }],
    limits: { max_workers: 1, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  void agentSessions(core).show("p1");
  await settle();
  target.querySelector<HTMLButtonElement>("[data-testid=needs-button]")?.click();
  await settle(ARM_MS);
  const row = words(target.querySelector("[data-testid=needs-row]"));
  expect(row).toContain("Broken build");
  expect(row).not.toContain("agent");
  // The word says Failed once; the line says why.
  expect(row?.match(/Failed/g)).toHaveLength(1);
});

it("marks each row with its project while several are open, and not with one", async () => {
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/shop", last_opened_ms: null, trusted: false };
  const ios = { id: "p2", name: "spark-ios", root: "/ios", last_opened_ms: null, trusted: false };
  core.addSession("p1", "Fix the typo", { state: "waiting_for_approval" });
  core.addSession("p2", "Add share sheet", { state: "waiting_for_approval" }).mode = "isolated";
  for (const [id, session, project] of [
    ["q1", "s1", "p1"],
    ["q2", "s2", "p2"],
  ] as const)
    core.pending.push({
      id,
      session,
      project,
      tool: "Bash",
      input: { command: "ls" },
      title: null,
      cwd: `/${project}`,
    });
  openProjects().join(shop);
  const workspace = new Workspace();
  workspace.project = shop;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void agentSessions(core).show("p1");
  void agentSessions(core).show("p2");
  await settle();
  const button = () => target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  button()?.click();
  await settle(ARM_MS);
  expect(target.querySelectorAll("[data-testid=needs-row] .pmark")).toHaveLength(0);
  button()?.click();
  openProjects().join(ios);
  button()?.click();
  await settle(ARM_MS);
  expect([...target.querySelectorAll("[data-testid=needs-row] .pmark")].map((m) => m.textContent)).toEqual([
    "SH",
    "SI",
  ]);
  // The other project's row has its mark: it does not also say "its copy of …" for a command that stays home.
  expect(target.querySelectorAll("[data-testid=needs-away]")).toHaveLength(0);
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
  // Another request of the same task: still one task waits, no news.
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  await settle();
  expect(words(button)).toBe("Needs you · 1");
  core.ask({ id: "q2", session: "s2", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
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

it("counts a task the Coordinator proposed, and its row opens the Coordinator", async () => {
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/shop", last_opened_ms: null, trusted: false };
  core.decides.set("p1", "asks");
  await core.call({ method: "coordinator.send", params: { project: "p1", text: "Fix the login" } });
  openProjects().join(shop);
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  expect(words(button)).toBe("Needs you · 1");
  button?.click();
  await settle(ARM_MS);
  const row = target.querySelector<HTMLButtonElement>("[data-testid=needs-proposal] button");
  expect(words(row)).toBe("Fix the login Waits to start");
  row?.click();
  await settle();
  expect(workspace.selected).toBe("coordinator");
  expect(target.querySelector("[data-testid=needs-list]")).toBeNull();
});

it("stays while the side covers the whole window, as Tasks, even with nothing waiting or working", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("[data-testid=needs-button]")).toBeNull();
  workspace.setSide({ open: true, width: "full" });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  expect(words(button)).toBe("Tasks");
  expect(button?.getAttribute("aria-label")).toBeNull();
  // Open, the tasks lie above the work, which dims behind them.
  button?.click();
  await settle();
  expect(target.querySelector("[data-testid=tasks-panel]")).not.toBeNull();
  expect(target.querySelector(".dim")).not.toBeNull();
  workspace.setSide({ width: "side" });
  await settle();
  expect(target.querySelector("[data-testid=needs-button]")).toBeNull();
  expect(target.querySelector(".dim")).toBeNull();
});

it("draws a working task's ring only while the list is out of sight; what waits always", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "waiting_for_approval" });
  core.addSession("p1", "Upgrade sqlx", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "shop", root: "/shop", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void agentSessions(core).show("p1");
  await settle();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  await settle();
  const glyphs = () =>
    [...target.querySelectorAll("[data-testid=needs-dots] .glyph")].map((g) => g.getAttribute("data-status"));
  // The list is open: its row turns for the working task, the top bar does not.
  expect(glyphs()).toEqual(["needs-you"]);
  layout.list = false;
  await settle();
  expect(glyphs()).toEqual(["needs-you", "working"]);
  layout.list = true;
  workspace.setSide({ open: true, width: "full" });
  await settle();
  expect(glyphs()).toEqual(["needs-you", "working"]);
});

it("lies over the page without stopping it: the page still scrolls, a press outside closes the list and does its own work", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "waiting_for_approval" });
  const page = document.createElement("button");
  document.body.append(page);
  const pressed = vi.fn();
  page.addEventListener("click", pressed);
  app = mount(TestHost, { target, props: { transport: core, workspace: new Workspace() } });
  void agentSessions(core).show("p1");
  await settle();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  await settle();
  const button = target.querySelector<HTMLButtonElement>("[data-testid=needs-button]");
  const list = () => target.querySelector("[data-testid=needs-list]");
  button?.click();
  await settle();
  expect(list()).not.toBeNull();
  // Not inert: the wheel and the press reach the page under it.
  expect(page.closest("[inert]")).toBeNull();
  page.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  page.click();
  await settle();
  expect(list()).toBeNull();
  expect(pressed).toHaveBeenCalledOnce();

  // A press on Needs you itself closes the list once, not closes and opens it again.
  button?.click();
  await settle();
  expect(list()).not.toBeNull();
  button?.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true }));
  button?.click();
  await settle();
  expect(list()).toBeNull();
  page.remove();
});
