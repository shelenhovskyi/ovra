import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { coordinatorBox } from "../coordinator/dock.svelte";
import { review } from "../inbox/fake-review";
import { CoreError } from "../lib/transport";
import { openProjects, resetOpenProjects } from "../shell/open-projects.svelte";
import { projectGroups as groups } from "../shell/project-groups.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { doneRows } from "./done-rows.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  // Archived and closed rows are remembered there: other files share this window.
  localStorage.clear();
  resetOpenProjects();
  doneRows.reset();
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const text = (selector: string) => [...target.querySelectorAll(selector)].map((e) => e.textContent?.trim());

it("pins the Coordinator, groups what waits, opens rows and walks them by keys", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Bump the lockfile", { state: "waiting_for_approval" });
  core.pending.push({
    id: "q1",
    session: "s2",
    project: "p1",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  const coordinator = target.querySelector<HTMLElement>('[data-row="coordinator"]');
  expect(coordinator?.getAttribute("aria-current")).toBe("page");
  // New replies are a dot, said in the tooltip; none on the open Coordinator, whose page reads them.
  expect(coordinator?.querySelector(".status")).toBeNull();
  expect(coordinator?.querySelector(".new")).toBeNull();
  // The hint is the key that works here (in a browser tab the browser keeps Ctrl+N), in the tooltip only.
  expect(coordinator?.querySelector("kbd")).toBeNull();
  expect(coordinator?.title).toContain("Alt+N");
  // What waits comes first, warm, with no heading: the rail's count already says it (owner's design, R1).
  expect(text(".group")).toEqual([]);
  expect(text("[data-row] .title")).toEqual(["Coordinator", "Bump the lockfile", "Fix the login form"]);
  expect(target.querySelector('[data-need-lead="s2"]')).not.toBeNull();
  expect(target.querySelector('[data-row="s2"]')?.classList.contains("warm")).toBe(true);
  // One Tab stop: the Coordinator row while it is open.
  expect([...target.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.tabIndex)).toEqual([0, -1, -1, -1]);

  // Arrows walk the rows.
  coordinator?.focus();
  coordinator?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  expect(document.activeElement?.getAttribute("data-row")).toBe("s2");
  // End jumps to the last row, Older at the foot; Up goes back to the last task.
  document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code: "End", bubbles: true }));
  expect(document.activeElement?.getAttribute("data-row")).toBe("older");
  document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowUp", bubbles: true }));
  expect(document.activeElement?.getAttribute("data-row")).toBe("s1");

  // Enter (a press) opens the task; it becomes the current row and the Tab stop.
  (document.activeElement as HTMLElement).click();
  await settle();
  expect(workspace.selected).toBe("s1");
  expect(target.querySelector('[data-row="s1"]')?.getAttribute("aria-current")).toBe("page");
  expect(coordinator?.getAttribute("aria-current")).toBeNull();
  expect(coordinator?.querySelector(".new")).not.toBeNull();
  expect(coordinator?.title).toContain(" · 2 new replies");
  expect(coordinator?.querySelector(".visually-hidden")?.textContent).toBe(", 2 new replies");
  expect(target.querySelector<HTMLElement>('[data-row="s1"]')?.tabIndex).toBe(0);

  // While the keyboard is in the list an answered task stays in place, then moves when it leaves.
  core.pending = [];
  core.emit({ type: "permissions.resolved", data: { id: "q1", decision: "allow" } });
  core.status("s2", { state: "working" });
  await settle();
  expect(text("[data-row] .title")).toEqual(["Coordinator", "Bump the lockfile", "Fix the login form"]);
  (document.activeElement as HTMLElement).blur();
  await settle();
  expect(text("[data-row] .title")).toEqual(["Coordinator", "Fix the login form", "Bump the lockfile"]);
});

it("gives each row a menu and lists the tasks in Search or run", async () => {
  localStorage.clear();
  const { contextMenu } = await import("../menu/context-menu.svelte");
  const { searchExtras } = await import("../palette/extras");
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Write the notes", { state: "idle" });
  core.addSession("p1", "Kept the fix", { state: "idle" });
  core.reviews = [review("r3", { session: "s3", state: "approved", can_undo_keep: true })];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  const labels = (row: string) => {
    target.querySelector(`[data-row="${row}"]`)?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true }));
    return contextMenu.open?.entries.map((e) => (e === "separator" ? e : e.label));
  };
  const pick = async (row: string, label: string) => {
    labels(row);
    const entry = contextMenu.open?.entries.find((e) => e !== "separator" && e.label === label);
    if (entry && entry !== "separator") await entry.run();
  };
  // Finished tasks are under the "N done" row.
  target.querySelector<HTMLElement>('[data-row="done:p1"]')?.click();
  await settle();
  // A working task can be stopped, a finished one archived.
  expect(labels("s1")).toEqual(["Open", "Change icon…", "Stop"]);
  expect(labels("s2")).toEqual(["Open", "Change icon…", "Start again", "Archive"]);
  // A keep stays undoable from its row until it is committed.
  expect(labels("s3")).toEqual(["Open", "Change icon…", "Undo keep", "Start again", "Archive"]);
  const undo = contextMenu.open?.entries.find((e) => e !== "separator" && e.label === "Undo keep");
  if (undo && undo !== "separator") await undo.run();
  expect(core.sent("review.undo_keep")[0]?.params).toEqual({ id: "r3" });
  contextMenu.open = null;

  // Change icon: the icons open under the row, and a press sets the task's kind for good.
  await pick("s1", "Change icon…");
  contextMenu.open = null;
  await settle();
  target.querySelector<HTMLElement>('[role=dialog][aria-label="Change icon"] button[aria-label="Tests"]')?.click();
  await settle();
  expect(core.sent("agents.set_kind")[0]?.params).toEqual({ session: "s1", kind: "tests" });
  expect(target.querySelector('[aria-label="Change icon"]')).toBeNull();
  expect(target.querySelector('[data-row="s1"] [data-kind]')?.getAttribute("data-kind")).toBe("tests");

  const extras = searchExtras();
  expect(extras?.entries().map((e) => e.label)).toEqual(["Fix the login form", "Write the notes", "Kept the fix"]);
  expect(extras?.forText("Add a test").map((e) => e.id)).toEqual(["ask:new"]);
  // "New task" starts one, even a question: never the Coordinator's answer in its place.
  coordinatorBox(core).project = "p1";
  await extras?.forText("Is it done?")[0]?.run();
  expect([core.sent("orchestration.start").length, core.sent("coordinator.send").length]).toEqual([1, 0]);
  workspace.openTask("s1");
  expect(extras?.forText("Add a test").map((e) => e.id)).toEqual(["ask:new", "ask:send"]);
});

it("answers a right-click on every row, and offers Archive on every task row that does not work", async () => {
  localStorage.clear();
  const { contextMenu } = await import("../menu/context-menu.svelte");
  /** Read through a function: TypeScript would keep `null` from the line that closed it. */
  const opened = () => contextMenu.open;
  // The done rows open, so every kind of row is drawn.
  doneRows.reset();
  doneRows.toggle("p1");
  const core = new FakeAgentCore();
  core.addSession("p1", "Working task", { state: "working" });
  core.addSession("p1", "Idle task", { state: "idle" });
  core.addSession("p1", "Stopped task", { state: "stopped" });
  core.addSession("p1", "Failed task", { state: "failed", message: "boom" });
  const lead = core.addSession("p1", "Lead", { state: "idle" }).id;
  const parts = ["Stopped part", "Working part"].map((t) => core.addSession("p1", t, { state: "stopped" }).id);
  core.status(parts[1] as string, { state: "working" });
  // A part whose task's lead is in no list here: it stands as a row of its own (the owner's
  // "Loader" task, 2026-12-11), and must act as a task row, not as a part with nothing to offer.
  const alone = core.addSession("p1", "Part alone", { state: "stopped" }).id;
  const worker = (session: string, i: number) => ({
    session,
    name: `part-${i}`,
    branch: `ovra/t/part-${i}`,
    worktree: `/wt/part-${i}`,
    kept: null,
  });
  const limits = { max_workers: 3, budget_micro_usd: null };
  core.tasks.push(
    { id: "t1", project: "p1", coordinator: lead, workers: parts.map(worker), limits, spent_micro_usd: 0 },
    { id: "t2", project: "p1", coordinator: "s99", workers: [worker(alone, 9)], limits, spent_micro_usd: 0 },
  );
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  const rows = [...target.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.getAttribute("data-row") ?? "");
  // The fixture draws every kind: the Coordinator, tasks, a task's agents, a lone part and the done fold.
  expect(rows).toEqual(expect.arrayContaining(["coordinator", "s1", lead, ...parts, alone, "done:p1"]));
  const sessionRows = new Set(["s1", "s2", "s3", "s4", lead, alone]);
  for (const row of rows) {
    contextMenu.open = null;
    const at = target.querySelector(`[data-row="${CSS.escape(row)}"]`);
    at?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
    const labels = opened()?.entries.flatMap((e) => (e === "separator" ? [] : [e.label])) ?? [];
    expect(labels.length, `right-click on row ${row}`).toBeGreaterThan(0);
    if (sessionRows.has(row)) expect(labels.includes("Archive"), `Archive on row ${row}`).toBe(row !== "s1");
  }
  // The menu key opens it too.
  contextMenu.open = null;
  target
    .querySelector("[data-row=coordinator]")
    ?.dispatchEvent(new KeyboardEvent("keydown", { code: "F10", shiftKey: true, bubbles: true, cancelable: true }));
  expect(opened()).not.toBeNull();

  // Archive on the lone part takes it out of the list.
  contextMenu.open = null;
  target.querySelector(`[data-row="${alone}"]`)?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true }));
  const archive = opened()?.entries.find((e) => e !== "separator" && e.label === "Archive");
  if (archive && archive !== "separator") await archive.run();
  await settle();
  expect(target.querySelector(`[data-row="${alone}"]`)).toBeNull();
  contextMenu.open = null;
});

it("marks the open row itself and slides no copy of its fill at rest", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "idle" });
  core.addSession("p1", "Add a test", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  const open = () =>
    [...target.querySelectorAll('[data-row][aria-current="page"]')].map((r) => r.getAttribute("data-row"));
  const sliding = () => target.querySelector(".rows")?.classList.contains("sliding");
  expect(open()).toEqual(["coordinator"]);
  workspace.openTask("s1");
  await settle();
  expect(open()).toEqual(["s1"]);
  workspace.openTask("s2");
  await settle();
  expect(open()).toEqual(["s2"]);
  // No motion in tests (durations read 0): the row's own fill shows at once.
  expect(sliding()).toBe(false);
});

it("leaves a stopped task for Earlier tasks once the Coordinator started it again", async () => {
  localStorage.clear();
  // The "N done" row open, so the stopped task shows as a row.
  doneRows.reset();
  doneRows.toggle("p1");
  const core = new FakeAgentCore();
  core.addSession("p1", "Slow refactor", { state: "stopped" });
  core.addSession("p1", "Slow refactor", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector('[data-row="s1"]')).not.toBeNull();

  core.say("p1", { kind: "you", text: "Go on with everything" });
  core.say("p1", { kind: "started", reply_to: 1, task: "t2", session: "s2", again: "s1" });
  await settle();
  expect(target.querySelector('[data-row="s1"]')).toBeNull();
  expect(target.querySelector('[data-row="s2"]')).not.toBeNull();
});

it("keeps a plan's progress off the list: it read as a task's progress (owner, 2026-12-08)", async () => {
  const core = new FakeAgentCore();
  core.plans.set("p1", {
    on: true,
    goal: "Ship",
    stops: [
      { title: "A", state: "done" },
      { title: "B", state: "now" },
    ],
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.textContent).not.toContain("1/2");
  expect(target.querySelector("svg circle.done")).toBeNull();
});
