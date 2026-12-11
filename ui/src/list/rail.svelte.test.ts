// The project rail and the panel beside it (docs/specs/project-rail.md):
// every open project on the rail, a count only for what waits, the panel
// with one project's tasks, a group's or Home.

import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { review } from "../inbox/fake-review";
import { registerCommand } from "../keys/commands";
import { CoreError } from "../lib/transport";
import { openProjects, resetOpenProjects } from "../shell/open-projects.svelte";
import { projectGroups as groups } from "../shell/project-groups.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { doneRows } from "./done-rows.svelte";
import { panelScope } from "./scope.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  localStorage.clear();
  resetOpenProjects();
  doneRows.reset();
  panelScope.set("project");
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const text = (selector: string) => [...target.querySelectorAll(selector)].map((e) => e.textContent?.trim());
const labels = (selector: string) => [...target.querySelectorAll(selector)].map((e) => e.getAttribute("aria-label"));
const press = (selector: string) => target.querySelector<HTMLElement>(selector)?.click();
const key = (at: Element | null | undefined, code: string, more: KeyboardEventInit = {}) =>
  at?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true, cancelable: true, ...more }));

const project = (id: string, name: string, root = `/Users/h/${name}`) => ({
  id,
  name,
  root,
  last_opened_ms: null,
  trusted: false,
});

/** Opens `projects` in the window, the first one shown, and mounts the list. */
async function open(core: FakeAgentCore, projects: ReturnType<typeof project>[], props: { narrow?: boolean } = {}) {
  core.projects.splice(0, core.projects.length, ...projects);
  for (const p of projects) openProjects().join(p);
  const workspace = new Workspace();
  workspace.project = projects[0] ?? null;
  app = mount(TestHost, { target, props: { transport: core, workspace, ...props } });
  await settle();
  return workspace;
}

it("puts every open project on the rail, counts only what waits, and shows one project's tasks", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "waiting_for_approval" });
  core.addSession("p2", "Set up the tasks", { state: "working" });
  core.addSession("p3", "Write the notes", { state: "idle" });
  core.pending.push({
    id: "q1",
    session: "s2",
    project: "p2",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  core.reviews = [review("r4", { session: "s4", project: "p3", state: "open" })];
  const workspace = await open(core, [project("p1", "shop"), project("p2", "spark-ios"), project("p3", "docs")]);

  // A count only for what waits for the person; a result to review is a dot with no number; work is not shown.
  expect(labels('[data-rail^="project:"]')).toEqual(["shop", "spark-ios, 1 needs you", "docs, ready to review"]);
  expect(text('[data-project="p2"] .count')).toEqual(["1"]);
  expect(target.querySelector('[data-project="p3"] .count')).toBeNull();
  expect(target.querySelector('[data-project="p3"] .ready')).not.toBeNull();
  expect(target.querySelector('[data-project="p1"] :is(.count, .ready)')).toBeNull();
  // Home is on top, then the projects; the shown one is current and the rail's one Tab stop.
  expect(target.querySelector("[data-rail]")?.getAttribute("data-rail")).toBe("home");
  expect(target.querySelector('[data-rail="project:p1"]')?.getAttribute("aria-current")).toBe("true");
  expect([...target.querySelectorAll<HTMLElement>("[data-rail]")].filter((b) => b.tabIndex === 0).length).toBe(1);

  // The panel holds the shown project's tasks alone, its Coordinator first.
  expect(text(".panel h2")).toEqual(["shop"]);
  expect(text(".panel [data-row] .title")).toEqual(["Coordinator", "Fix the login form"]);

  // Another avatar: its project becomes the window's, its Coordinator opens, and its tasks fill the panel.
  press('[data-rail="project:p2"]');
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p2", "coordinator"]);
  expect(text(".panel [data-row] .title")).toEqual(["Coordinator", "Add share sheet", "Set up the tasks"]);
  // A task row opens in place.
  press('[data-row="s3"]');
  await settle();
  expect(workspace.selected).toBe("s3");

  // Mod+1…9 opens the project in that place on the rail (a browser tab: Mod+Alt).
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "Digit3", ctrlKey: true, altKey: true, bubbles: true }));
  await settle();
  expect(workspace.project?.id).toBe("p3");
  window.dispatchEvent(new KeyboardEvent("keydown", { code: "Digit9", ctrlKey: true, altKey: true, bubbles: true }));
  await settle();
  expect(workspace.project?.id).toBe("p3");
});

it("tucks projects with nothing going on into +N, by name, and opens one from its list", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "stopped" });
  core.addSession("p3", "Tidy", { state: "stopped" });
  const workspace = await open(core, [project("p1", "shop"), project("p3", "zeta"), project("p2", "alpha")]);

  expect(labels('[data-rail^="project:"]')).toEqual(["shop"]);
  const tile = target.querySelector<HTMLElement>('[data-rail="quiet"]');
  expect([tile?.textContent?.trim(), tile?.getAttribute("aria-label")]).toEqual(["+2", "2 quiet projects"]);
  tile?.click();
  await settle();
  // Its field takes the keys at once; the names come in order, unsorted by anything else.
  const field = document.querySelector<HTMLInputElement>('input[aria-label="Find a project"]');
  expect(document.activeElement).toBe(field);
  expect(
    [...document.querySelectorAll('[aria-label="Quiet projects"] [data-pick] .name')].map((r) => r.textContent?.trim()),
  ).toEqual(["alpha", "zeta"]);
  document.querySelector<HTMLElement>('[aria-label="Quiet projects"] [data-pick]')?.click();
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p2", "coordinator"]);
  // The shown project stays on the rail while it is shown, quiet or not.
  expect(labels('[data-rail^="project:"]')).toEqual(["shop", "alpha"]);

  // Work starts in a quiet project: it comes out of +N by itself.
  core.status("s3", { state: "working" });
  await settle();
  expect(labels('[data-rail^="project:"]')).toEqual(["shop", "zeta", "alpha"]);
  expect(target.querySelector('[data-rail="quiet"]')).toBeNull();
});

it("keeps a project on the rail while its Coordinator works, something of it waits, or its kept changes wait", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "stopped" });
  core.addSession("p3", "Build prototype skills", { state: "idle" });
  core.addSession("p4", "Bump deps", { state: "idle" });
  core.say("p2", { kind: "you", text: "Tidy the readme" });
  const log = core.coordinator.get("p2");
  if (log) log.answering = [1];
  core.reviews = [
    review("r3", {
      session: "s3",
      project: "p3",
      state: "open",
      check: { state: "failed", command: "just test", detail: "1 failed" },
    }),
    review("r4", { session: "s4", project: "p4", state: "approved", can_undo_keep: true }),
  ];
  await open(core, [project("p1", "shop"), project("p2", "ios"), project("p3", "skills"), project("p4", "deps")]);
  expect(labels('[data-rail^="project:"]').map((l) => l?.split(",")[0])).toEqual(["shop", "ios", "skills", "deps"]);

  // Once the kept changes are committed nothing goes on there: it goes quiet.
  core.reviews = [
    core.reviews[0] as (typeof core.reviews)[number],
    review("r4", { session: "s4", project: "p4", state: "approved" }),
  ];
  core.emit({ type: "review.changed", data: { project: "p4", id: "r4" } });
  await settle();
  expect(labels('[data-rail^="project:"]').map((l) => l?.split(",")[0])).toEqual(["shop", "ios", "skills"]);
  expect(target.querySelector('[data-rail="quiet"]')?.textContent?.trim()).toBe("+1");
});

it("shows a group as a word over its projects, and its panel with the group's Coordinator first", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Add share sheet", { state: "waiting_for_approval" });
  core.addSession("p2", "Speed up search", { state: "working" });
  core.pending.push({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  core.groups.push({ id: "g1", name: "spark", projects: ["p1", "p2"] });
  // The groups come back late, as at launch: till then nothing is drawn, so nothing moves a moment later.
  let answer = () => {};
  const late = new Promise<void>((resolve) => (answer = resolve));
  const call = core.call.bind(core);
  core.call = (async (request: Parameters<typeof call>[0]) => {
    if (request.method === "projects.groups") await late;
    return call(request);
  }) as typeof core.call;
  const workspace = await open(core, [project("p1", "ios", "/h/spark/ios"), project("p2", "api", "/h/spark/api")]);
  expect(target.querySelector("[data-rail]")).toBeNull();
  answer();
  await settle();

  // A group is a word on a plate over its projects' avatars, never a project's square; it sums what waits.
  const frame = target.querySelector('[data-group="g1"]');
  expect(frame?.getAttribute("role")).toBe("group");
  expect(frame?.querySelector(".pmark:not(.avatar .pmark)")).toBeNull();
  expect(text('[data-rail="group:g1"]')).toEqual(["spark"]);
  expect(labels('[data-rail="group:g1"]')).toEqual(["Open group spark, 1 needs you"]);
  expect(labels('[data-group="g1"] [data-rail^="project:"]')).toEqual(["ios, 1 needs you", "api"]);

  press('[data-rail="group:g1"]');
  await settle();
  expect(workspace.over).toEqual({ key: "group:g1", name: "spark" });
  expect(target.querySelector('[data-rail="group:g1"]')?.getAttribute("aria-current")).toBe("true");
  expect(text(".panel .crumb")).toEqual(["Group · 2 projects"]);
  expect(text(".panel h2")).toEqual(["spark"]);
  expect(text(".panel [data-row] .title")).toEqual(["Coordinator", "Add share sheet", "Speed up search"]);
  expect(target.querySelector(".panel [data-row]")?.getAttribute("data-row")).toBe("group:g1");
  // Each project of the group heads its own tasks, and opens on a press.
  expect(text(".panel .who .name")).toEqual(["ios", "api"]);
  press('.panel [data-row="project:p2"]');
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p2", "coordinator"]);
  // A project of a group shows its group as a way back.
  expect(text(".panel .crumb")).toEqual(["spark ›"]);
  press(".panel .crumb");
  await settle();
  expect(workspace.over?.key).toBe("group:g1");

  // Read only shows as a muted name.
  core.groups.splice(0, 1, { id: "g1", name: "spark", projects: ["p1", "p2"], read_only: ["p2"] });
  await groups(core).load();
  await settle();
  expect(target.querySelector('.panel [data-row="project:p2"] .muted')).not.toBeNull();
});

it("opens Home from the top of the rail: what waits in every project, and opens it in its project", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "waiting_for_approval" });
  core.pending.push({
    id: "q1",
    session: "s2",
    project: "p2",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  const workspace = await open(core, [project("p1", "shop"), project("p2", "ios")]);

  press('[data-rail="home"]');
  await settle();
  expect(workspace.over).toEqual({ key: "home", name: "Home" });
  expect(target.querySelector('[data-rail="home"]')?.getAttribute("aria-current")).toBe("true");
  expect(text(".panel .group")).toEqual(["Needs you · 1"]);
  expect(text(".panel [data-row] .name")).toEqual(["Add share sheet"]);
  expect(text(".panel .foot")).toEqual(["1 agent working in 1 project"]);
  press('.panel [data-row^="home:"]');
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p2", "s2"]);
  // The panel follows it into its project, where the task is the open row.
  expect(target.querySelector('[data-rail="project:p2"]')?.getAttribute("aria-current")).toBe("true");
  expect(target.querySelector('.panel [data-row="s2"]')?.getAttribute("aria-current")).toBe("page");
});

it("keeps the last day's finished tasks in one Done block, with Older for the rest", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Write the notes", { state: "stopped" });
  core.addSession("p1", "Rename the loader", { state: "stopped" });
  const workspace = await open(core, [project("p1", "demo")]);

  const line = target.querySelector<HTMLElement>('[data-row="done:p1"]');
  expect([line?.textContent?.trim(), line?.getAttribute("aria-expanded")]).toEqual(["Done · 2", "false"]);
  expect(text(".panel [data-row] .title")).toEqual(["Coordinator", "Fix the login form"]);
  expect(target.querySelector('[data-row="older"]')).toBeNull();

  line?.click();
  await settle();
  expect(text(".row.quiet .title")).toEqual(["Write the notes", "Rename the loader"]);
  expect(localStorage.getItem("ovra.list.done_open")).toBe('["p1"]');
  expect(text('[data-row="older"]')).toEqual(["Older"]);
  // A done task opened from there stays in its place, highlighted.
  press('[data-row="s3"]');
  await settle();
  expect(workspace.selected).toBe("s3");
  expect(target.querySelector('[data-row="s3"]')?.getAttribute("aria-current")).toBe("page");
  // Older opens the earlier tasks in the centre, the window's command for them.
  const ran: string[] = [];
  const off = registerCommand({ id: "agents.history", title: "Earlier tasks", run: () => void ran.push("earlier") });
  press('[data-row="older"]');
  off();
  expect(ran).toEqual(["earlier"]);
});

it("folded to glyphs, the Done block shows its count, not a lone chevron", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Write the notes", { state: "stopped" });
  core.addSession("p1", "Rename the loader", { state: "stopped" });
  await open(core, [project("p1", "demo")], { narrow: true });

  const line = target.querySelector<HTMLElement>('[data-row="done:p1"]');
  expect(line?.querySelector(".chevron")).toBeNull();
  expect(line?.querySelector(".num")?.textContent).toBe("2");
  expect(line?.getAttribute("title")).toBe("Show 2 done");
  line?.click();
  await settle();
  expect(line?.getAttribute("title")).toBe("Hide 2 done");
});

it("filters the tasks by words and by state with Mod+F in the list, and Esc gives them back", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Bump the lockfile", { state: "waiting_for_approval" });
  core.addSession("p1", "Fix the docs", { state: "working" });
  core.addSession("p2", "Fix the share sheet", { state: "working" });
  core.pending.push({
    id: "q1",
    session: "s2",
    project: "p1",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  await open(core, [project("p1", "shop"), project("p2", "ios")]);

  const coordinator = target.querySelector<HTMLElement>('[data-row="coordinator"]');
  coordinator?.focus();
  key(coordinator, "KeyF", { ctrlKey: true });
  await settle();
  const field = target.querySelector<HTMLInputElement>('input[aria-label="Filter tasks"]');
  expect(document.activeElement).toBe(field);
  if (field) field.value = "fix";
  field?.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  expect(text(".panel [data-row] .title")).toEqual(["Fix the login form", "Fix the docs"]);
  expect(text(".panel [data-row] mark")).toEqual(["Fix", "Fix"]);

  // All projects: the other projects' matches too, each under its project's name.
  press('.chips [aria-pressed="false"]:last-child');
  await settle();
  expect(text(".panel [data-row] .title")).toEqual(["Fix the login form", "Fix the docs", "Fix the share sheet"]);
  // A state chip: only what needs the person, words or not.
  if (field) field.value = "";
  field?.dispatchEvent(new Event("input", { bubbles: true }));
  [...target.querySelectorAll<HTMLElement>(".chips .chip")].find((c) => c.textContent === "Needs you")?.click();
  await settle();
  expect(text(".panel [data-row] .title")).toEqual(["Bump the lockfile"]);

  key(field, "Escape");
  await settle();
  expect(target.querySelector(".finder")).toBeNull();
  expect(text(".panel [data-row] .title")).toEqual([
    "Coordinator",
    "Bump the lockfile",
    "Fix the login form",
    "Fix the docs",
  ]);
});

it("walks between the rail and the panel with Left and Right", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "working" });
  await open(core, [project("p1", "shop"), project("p2", "ios")]);

  const row = target.querySelector<HTMLElement>('[data-row="s1"]');
  row?.focus();
  key(row, "ArrowLeft");
  expect(document.activeElement?.getAttribute("data-rail")).toBe("project:p1");
  key(document.activeElement, "ArrowDown");
  expect(document.activeElement?.getAttribute("data-rail")).toBe("project:p2");
  key(document.activeElement, "ArrowRight");
  expect(document.activeElement?.closest(".panel")).not.toBeNull();
});

it("hangs a task started in another project on its lead's branch, and says where it came from in its own", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Gather the process", { state: "working" });
  core.addSession("p2", "Research the docs", { state: "working" });
  const solo = (id: string, project: string, session: string) => ({
    id,
    project,
    coordinator: null,
    workers: [{ session, name: "agent", branch: `ovra/${id}/agent`, worktree: `/wt/${id}`, kept: null }],
    limits: { max_workers: 1, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.tasks = [solo("t1", "p1", "s1"), { ...solo("t1", "p2", "s2"), serves: { project: "p1", task: "t1" } }];
  const tpl = project("p1", "template");
  const docs = project("p2", "spark-docs");
  // The lead's start_task opened spark-docs; the window never opened it.
  core.projects.splice(0, core.projects.length, tpl, docs);
  openProjects().join(tpl);
  const workspace = new Workspace();
  workspace.project = tpl;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  await settle();

  // On the lead's branch: the other project's mark, the name and ↗; said in words for a screen reader.
  const part = target.querySelector<HTMLElement>('[data-testid="agent-row"][data-row="s2"]');
  expect(part?.querySelector(".pmark")).not.toBeNull();
  expect(part?.querySelector(".away")).not.toBeNull();
  expect(part?.title).toBe("Research the docs · Working · in spark-docs");
  expect(part?.querySelector(".visually-hidden")?.textContent).toMatch(/^, in spark-docs, /);
  expect(text(".panel > .body > .block [data-row] .title")).toEqual(["Gather the process"]);

  // Its project does not open (its folder was taken away): the press still opens the task, here.
  core.failNext.set("projects.open", new CoreError({ code: "not_found", message: "/Users/h/spark-docs: gone" }));
  part?.click();
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p1", "s2"]);
  workspace.openCoordinator();
  target.querySelector<HTMLElement>('[data-row="s2"]')?.click();
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p2", "s2"]);

  // In its own project the task says whom it serves, and a press opens the lead.
  const from = target.querySelector<HTMLElement>('[data-row="from:s2"]');
  expect(from?.textContent?.trim()).toBe("from template · Gather the process");
  from?.click();
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p1", "s1"]);
});
