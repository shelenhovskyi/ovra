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
  // The other tasks follow the warm group without a heading of their own.
  expect(text(".group")).toEqual(["Needs you"]);
  expect(text("[data-row] .title")).toEqual(["Coordinator", "Bump the lockfile", "Fix the login form"]);
  expect(target.querySelector('[data-need-lead="s2"]')).not.toBeNull();
  expect(target.querySelector('[data-row="s2"]')?.classList.contains("warm")).toBe(true);
  // One Tab stop: the Coordinator row while it is open.
  expect([...target.querySelectorAll<HTMLElement>("[data-row]")].map((r) => r.tabIndex)).toEqual([0, -1, -1]);

  // Arrows walk the rows; End jumps to the last.
  coordinator?.focus();
  coordinator?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  expect(document.activeElement?.getAttribute("data-row")).toBe("s2");
  document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code: "End", bubbles: true }));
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
  // The heading over the row that stays goes at once: nothing waits, and nothing says so.
  expect(text(".group")).toEqual([]);
  (document.activeElement as HTMLElement).blur();
  await settle();
  expect(text(".group")).toEqual([]);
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

it("shows each open project as a block, folds one to its glyph, and opens another's task in its project", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/Users/h/Projects/shop", last_opened_ms: null, trusted: false };
  const ios = { id: "p2", name: "spark-ios", root: "/Users/h/apps/spark-ios", last_opened_ms: null, trusted: false };
  core.projects.push(shop, ios);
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
  core.addSession("p2", "Set up the tasks", { state: "working" });
  openProjects().join(shop);
  openProjects().join(ios);
  const workspace = new Workspace();
  workspace.project = shop;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  expect(text(".block .name")).toEqual(["shop", "spark-ios"]);
  expect(text(".pmark")).toEqual(["SH", "SI"]);
  // Several blocks: the warm rows say it in each block, no heading.
  expect(text(".group")).toEqual([]);
  // Each project keeps its own Coordinator, its block's head; Home above them is over all (ADR 0038).
  expect(text("[data-row] .title")).toEqual(["Home", "Fix the login form", "Add share sheet", "Set up the tasks"]);
  // A block's rows run on without a gap after the warm ones: no heading there to close.
  expect(target.querySelector('[data-project="p2"] .gap')).toBeNull();
  // Each head says the folder the project sits in; new replies are a dot on the window's project's mark, in words in the tooltip.
  expect(text(".head .sub")).toEqual(["Projects", "apps"]);
  expect(target.querySelector('[data-row="coordinator:p1"] .new')).toBeNull();
  workspace.openTask("s1");
  await settle();
  const head = target.querySelector<HTMLElement>('[data-row="coordinator:p1"]');
  expect([head?.querySelector(".new") !== null, target.querySelector('[data-row="coordinator:p2"] .new')]).toEqual([
    true,
    null,
  ]);
  // One line each: what a press does and its key, where it lives, the replies (a typed "\n" once showed as two characters).
  expect(head?.title.split("\n")).toEqual([
    "Open the shop Coordinator · Ctrl+Alt+1",
    "~/Projects/shop",
    "2 new replies",
  ]);
  expect(head?.querySelector(".visually-hidden")?.textContent).toBe(", 2 new replies");
  expect(target.querySelector('[data-row="coordinator"]')).toBeNull();

  // Folded: the head alone, with the glyph of what waits there.
  target.querySelectorAll<HTMLElement>(".fold")[1]?.click();
  await settle();
  expect(text("[data-row] .title")).toEqual(["Home", "Fix the login form"]);
  expect(target.querySelector('[data-project="p2"] .fold')?.getAttribute("aria-expanded")).toBe("false");
  expect(target.querySelector('[data-project="p2"] .visually-hidden')?.textContent).toBe("Wants approval");
  // The glyph stands at the head's end, where More (which shows before the end) never covers it.
  expect(target.querySelector('[data-project="p2"] .end > .glyph')).not.toBeNull();
  target.querySelectorAll<HTMLElement>(".fold")[1]?.click();
  await settle();

  // A task of the other block: its project becomes the window's, and the task is open.
  target.querySelector<HTMLElement>('[data-row="s2"]')?.click();
  await settle();
  expect(workspace.project?.id).toBe("p2");
  expect(workspace.selected).toBe("s2");

  // The other block's Coordinator opens that project's own Coordinator.
  target.querySelector<HTMLElement>('[data-row="coordinator:p1"]')?.click();
  await settle();
  expect(workspace.project?.id).toBe("p1");
  expect(workspace.selected).toBe("coordinator");
  expect(target.querySelector('[data-row="coordinator:p1"]')?.getAttribute("aria-current")).toBe("page");
  expect(target.querySelector('[data-row="coordinator:p2"]')?.getAttribute("aria-current")).toBeNull();
});

it("shows a group as one block whose head opens the group's Coordinator", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const ios = { id: "p1", name: "ios", root: "/h/spark/ios", last_opened_ms: null, trusted: false };
  const api = { id: "p2", name: "api", root: "/h/spark/api", last_opened_ms: null, trusted: false };
  core.projects.splice(0, core.projects.length, ios, api);
  core.groups.push({ id: "g1", name: "spark", projects: ["p1", "p2"] });
  openProjects().join(ios);
  openProjects().join(api);
  // The groups come back late, as at launch: till then no block is drawn, so none moves a moment later.
  let answer = () => {};
  const late = new Promise<void>((resolve) => (answer = resolve));
  const call = core.call.bind(core);
  core.call = (async (request: Parameters<typeof call>[0]) => {
    if (request.method === "projects.groups") await late;
    return call(request);
  }) as typeof core.call;
  const workspace = new Workspace();
  workspace.project = ios;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("[data-project]")).toBeNull();
  expect(target.querySelector('[data-row="home"]')).toBeNull();
  expect(target.querySelector(".offer")).toBeNull();
  answer();
  await settle();
  const group = target.querySelector<HTMLElement>('[data-group="g1"]');
  expect(group?.querySelector(".ghead .name")?.textContent).toBe("spark");
  expect([...(group?.querySelectorAll(".block .name") ?? [])].map((n) => n.textContent)).toEqual(["ios", "api"]);
  // The heading never takes a project's shape: no mark, no second line; a project in it has no folder line,
  // which would only repeat the group's name (owner, 2026-12-11).
  const ghead = group?.querySelector(".ghead");
  expect(ghead?.querySelector(".pmark, .mark, .sub")).toBeNull();
  expect(ghead?.querySelector(".count")).toBeNull();
  expect(group?.querySelector('[data-project="p1"] .sub')).toBeNull();
  // Folded, the heading says how many projects it holds.
  ghead?.querySelector<HTMLElement>(".fold")?.click();
  await settle();
  expect(group?.querySelector(".ghead .count")?.textContent).toBe("2");
  expect(group?.querySelector("[data-project]")).toBeNull();
  group?.querySelector<HTMLElement>(".ghead .fold")?.click();
  await settle();
  // Read only shows as a muted name and a quiet eye alone.
  core.groups.splice(0, 1, { id: "g1", name: "spark", projects: ["p1", "p2"], read_only: ["p2"] });
  await groups(core).load();
  await settle();
  expect(target.querySelector('[data-project="p2"] .name.muted + .ro')?.getAttribute("title")).toBe(
    "Read only: agents only read it",
  );
  expect(target.querySelector('[data-project="p1"] .ro')).toBeNull();
  // Sharing a parent folder offers nothing more: they are a group already.
  expect(target.querySelector(".offer")).toBeNull();
  group?.querySelector<HTMLElement>('[data-row="group:g1"]')?.click();
  await settle();
  expect(workspace.over).toEqual({ key: "group:g1", name: "spark" });
  expect(group?.querySelector('[data-row="group:g1"]')?.getAttribute("aria-current")).toBe("page");
  // Home sits above all blocks once several projects are open, over all of them.
  const home = target.querySelector<HTMLElement>('[data-row="home"]');
  expect(home?.textContent?.trim()).toBe("Home");
  home?.click();
  await settle();
  expect(workspace.over).toEqual({ key: "home", name: "Home" });
  expect(home?.getAttribute("aria-current")).toBe("page");
  expect(group?.querySelector('[data-row="group:g1"]')?.getAttribute("aria-current")).toBeNull();
});

it("draws a project with nothing going on as one quiet line, and grows it back into its card when work starts", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/Users/h/Projects/shop", last_opened_ms: null, trusted: false };
  const ios = { id: "p2", name: "ios", root: "/Users/h/apps/ios", last_opened_ms: null, trusted: false };
  core.projects.push(shop, ios);
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "stopped" });
  openProjects().join(shop);
  openProjects().join(ios);
  const workspace = new Workspace();
  workspace.project = shop;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const quiet = () => [...target.querySelectorAll(".block")].map((b) => b.classList.contains("quiet"));

  // The project with work keeps its card; the one whose tasks are all done is a line, its done tasks a grey word.
  expect(quiet()).toEqual([false, true]);
  expect(text('[data-project="p2"] .later')).toEqual(["1 done"]);
  expect(target.querySelector('[data-project="p2"] .done')).toBeNull();
  expect(target.querySelector('[data-project="p2"] .fold')?.getAttribute("tabindex")).toBe("-1");

  // Opening its done tasks makes it a card again; folding them back, a line.
  target.querySelector<HTMLElement>('[data-project="p2"] .later')?.click();
  await settle();
  expect(quiet()).toEqual([false, false]);
  expect(text('[data-project="p2"] [data-row] .title')).toEqual(["Add share sheet"]);
  target.querySelector<HTMLElement>('[data-project="p2"] .done')?.click();
  await settle();
  expect(quiet()).toEqual([false, true]);
  expect(target.querySelector('[data-project="p2"] .done')).toBeNull();

  // Work starts there: the card comes back, and the finished project goes quiet in turn.
  core.status("s2", { state: "working" });
  core.status("s1", { state: "stopped" });
  await settle();
  expect(quiet()).toEqual([true, false]);
  expect(text('[data-project="p2"] [data-row] .title')).toEqual(["Add share sheet"]);
});

it("keeps a project whose Coordinator works a card while another project is open, and says so", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/Users/h/Projects/shop", last_opened_ms: null, trusted: false };
  const ios = { id: "p2", name: "ios", root: "/Users/h/apps/ios", last_opened_ms: null, trusted: false };
  core.projects.push(shop, ios);
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "stopped" });
  // ios's Coordinator answers the person's line; the window shows shop.
  core.say("p2", { kind: "you", text: "Tidy the readme" });
  const log = core.coordinator.get("p2");
  if (log) log.answering = [1];
  openProjects().join(shop);
  openProjects().join(ios);
  const workspace = new Workspace();
  workspace.project = shop;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const quiet = () => [...target.querySelectorAll(".block")].map((b) => b.classList.contains("quiet"));

  // Something goes on there (owner, 2026-12-10): a card with its Coordinator's word, never a one-line project.
  expect(quiet()).toEqual([false, false]);
  expect(text('[data-project="p2"] .status')).toEqual(["· Working"]);

  // It answered: the reply waits for the person there, so the card stays and its mark has the new-reply dot.
  core.say("p2", { kind: "reply", reply_to: 1, text: "Done." });
  await settle();
  expect(quiet()).toEqual([false, false]);
  expect(target.querySelector('[data-project="p2"] .new')).not.toBeNull();
  // Once the person read it, nothing goes on there: now it is a quiet line.
  await core.call({ method: "coordinator.read", params: { project: "p2" } });
  await settle();
  expect(quiet()).toEqual([false, true]);
  expect(target.querySelector('[data-project="p2"] .new')).toBeNull();
});

it("keeps a project a card while anything of it is on the Needs you list, a failed check too", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/Users/h/Projects/shop", last_opened_ms: null, trusted: false };
  const ios = { id: "p2", name: "ios", root: "/Users/h/apps/ios", last_opened_ms: null, trusted: false };
  core.projects.push(shop, ios);
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Build prototype skills", { state: "idle" });
  core.reviews = [
    review("r2", {
      session: "s2",
      project: "p2",
      state: "open",
      check: { state: "failed", command: "just test", detail: "1 failed" },
    }),
  ];
  openProjects().join(shop);
  openProjects().join(ios);
  const workspace = new Workspace();
  workspace.project = shop;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const quiet = () => [...target.querySelectorAll(".block")].map((b) => b.classList.contains("quiet"));

  expect(quiet()).toEqual([false, false]);
  expect(text('[data-project="p2"] [data-row] .title')).toEqual(["Build prototype skills"]);
});

it("keeps a project whose kept changes nobody committed yet a card, not a quiet line", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const shop = { id: "p1", name: "shop", root: "/Users/h/Projects/shop", last_opened_ms: null, trusted: false };
  const ios = { id: "p2", name: "ios", root: "/Users/h/apps/ios", last_opened_ms: null, trusted: false };
  core.projects.push(shop, ios);
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p2", "Add share sheet", { state: "idle" });
  core.reviews = [review("r2", { session: "s2", project: "p2", state: "approved", can_undo_keep: true })];
  openProjects().join(shop);
  openProjects().join(ios);
  const workspace = new Workspace();
  workspace.project = shop;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const quiet = () => [...target.querySelectorAll(".block")].map((b) => b.classList.contains("quiet"));

  // Its task is done and folded, but its changes wait for a commit: the card and its "1 done" row stay.
  expect(quiet()).toEqual([false, false]);
  expect(text('[data-project="p2"] .done .count')).toEqual(["1 done"]);
  // Once committed (the keep can no longer be undone) nothing goes on there: a quiet line.
  core.reviews = [review("r2", { session: "s2", project: "p2", state: "approved", can_undo_keep: false })];
  core.emit({ type: "review.changed", data: { project: "p2", id: "r2" } });
  await settle();
  expect(quiet()).toEqual([false, true]);
});

it("shows no block head while one project is open", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector(".block .head")).toBeNull();
  expect(text(".foot .grow")).toEqual(["Open a folder…", "Earlier tasks"]);
});

it("folds finished tasks into one N done row that opens in place and is remembered", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Write the notes", { state: "stopped" });
  core.addSession("p1", "Rename the loader", { state: "stopped" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  const line = target.querySelector<HTMLElement>('[data-row="done:p1"]');
  expect(line?.textContent?.trim()).toBe("2 done");
  expect(line?.getAttribute("aria-expanded")).toBe("false");
  expect(text("[data-row] .title")).toEqual(["Coordinator", "Fix the login form"]);

  line?.click();
  await settle();
  expect(line?.getAttribute("aria-expanded")).toBe("true");
  expect(text("[data-row] .title")).toEqual([
    "Coordinator",
    "Fix the login form",
    "Write the notes",
    "Rename the loader",
  ]);
  // The rows under the fold are the quiet ones: secondary, the live task is not.
  expect(text(".row.quiet .title")).toEqual(["Write the notes", "Rename the loader"]);
  expect(localStorage.getItem("ovra.list.done_open")).toBe('["p1"]');

  // Opened from under the open fold, a done task stays there, highlighted.
  target.querySelector<HTMLElement>('[data-row="s3"]')?.click();
  await settle();
  expect(workspace.selected).toBe("s3");
  expect(line?.textContent?.trim()).toBe("2 done");
  expect(text(".row.quiet .title")).toEqual(["Write the notes", "Rename the loader"]);
  expect(target.querySelector('[data-row="s3"]')?.getAttribute("aria-current")).toBe("page");
  workspace.selected = "coordinator";
  await settle();

  // Opened while the fold is shut, it is a row of its own while open; one finished task alone folds too.
  line?.click();
  workspace.selected = "s2";
  await settle();
  expect(target.querySelector('[data-row="done:p1"]')?.textContent?.trim()).toBe("1 done");
  expect(text("[data-row] .title")).toEqual(["Coordinator", "Fix the login form", "Write the notes"]);
});

it("folded to glyphs, the N done row shows its count, not a lone chevron", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Write the notes", { state: "stopped" });
  core.addSession("p1", "Rename the loader", { state: "stopped" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace, rail: true } });
  await settle();

  const line = target.querySelector<HTMLElement>('[data-row="done:p1"]');
  expect(line?.querySelector(".chevron")).toBeNull();
  expect(line?.querySelector(".num")?.textContent).toBe("2");
  expect(line?.getAttribute("title")).toBe("Show 2 done");
  line?.click();
  await settle();
  expect(line?.getAttribute("title")).toBe("Hide 2 done");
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

it("opens the open block's Nth row with Mod+N: the Coordinator first, then its tasks", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "waiting_for_approval" });
  core.addSession("p1", "Write the notes", { state: "working" });
  core.addSession("p1", "Old one", { state: "stopped" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // A browser tab here: Mod+Alt, as the tooltip says.
  const press = (code: string) =>
    window.dispatchEvent(new KeyboardEvent("keydown", { code, ctrlKey: true, altKey: true, bubbles: true }));

  expect(target.querySelector('[data-row="s2"]')?.getAttribute("title")).toMatch(/ · Ctrl\+Alt\+3$/);
  press("Digit3");
  await settle();
  expect(workspace.selected).toBe("s2");
  press("Digit1");
  await settle();
  expect(workspace.selected).toBe("coordinator");
  // The finished task is under its fold, open or not, and Later's rows are no tasks: no row 4.
  core.keepLater("p1", "Tidy the readme");
  await settle();
  target.querySelector<HTMLElement>('[data-row="done:p1"]')?.click();
  target.querySelector<HTMLElement>('[data-row="later:p1"]')?.click();
  await settle();
  expect(target.querySelector('[data-row="s3"]')).not.toBeNull();
  expect(target.textContent).toContain("Tidy the readme");
  press("Digit4");
  await settle();
  expect(workspace.selected).toBe("coordinator");
});

it("lists a task an agent started in a project the window does not show under its task, and opens it there", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const tpl = { id: "p1", name: "ai-dev-process-template", root: "/Users/h/tpl", last_opened_ms: null, trusted: false };
  const docs = {
    id: "p2",
    name: "spark-docs",
    root: "/Users/h/spark/spark-docs",
    last_opened_ms: null,
    trusted: false,
  };
  core.projects = [tpl, docs];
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
  // The lead's start_task opened spark-docs as a project; the window never showed it as a block.
  core.tasks = [solo("t1", "p1", "s1"), { ...solo("t1", "p2", "s2"), serves: { project: "p1", task: "t1" } }];
  const workspace = new Workspace();
  workspace.project = tpl;
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  await settle();

  expect(text("[data-row] .title")).toEqual(["Coordinator", "Gather the process", "Research the docs"]);
  expect(target.querySelector('[data-row="s2"] .repo')?.textContent).toBe("spark-docs");

  // Its project does not open (its folder was taken away, 2026-12-11): the press still opens the task, here.
  core.failNext.set("projects.open", new CoreError({ code: "not_found", message: "/Users/h/spark/spark-docs: gone" }));
  target.querySelector<HTMLElement>('[data-row="s2"]')?.click();
  await settle();
  expect([workspace.project?.id, workspace.selected]).toEqual(["p1", "s2"]);

  workspace.openCoordinator();
  target.querySelector<HTMLElement>('[data-row="s2"]')?.click();
  await settle();
  expect(workspace.project?.id).toBe("p2");
  expect(workspace.selected).toBe("s2");
});
