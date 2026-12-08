import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { browserPicks } from "../browser/picks.svelte";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { listCommands } from "../keys/commands";
import type { CoreEvent, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
import { openReview } from "../review/open-review.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { terminalProjects } from "../terminal/sessions.svelte";
import { changesWidth } from "./changes-width";
import { HiddenTabs, hiddenTabs } from "./hidden-tabs.svelte";
import {
  changeCount,
  changedSessions,
  foldParts,
  loadSide,
  railItems,
  railShown,
  saveSide,
  shownTabs,
  tabChoices,
} from "./model";
import { sidePick } from "./pick.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  localStorage.clear();
  sidePick.part = null;
});

const railIds = (selected: string, has = {}) => {
  const { task, project } = railItems(selected, has);
  return { task: task.map((t) => t.id), project: project.map((t) => t.id) };
};

it("splits the rail into the task's buttons and the project's; the Coordinator page has only the project's", () => {
  expect(railIds("t")).toEqual({
    task: ["changes", "commands", "preview", "activity"],
    project: ["files", "git", "terminal"],
  });
  expect(railIds("t", { parts: true, simulator: true, monitor: true, logs: true })).toEqual({
    task: ["parts", "changes", "commands", "preview", "logs", "activity", "monitor"],
    project: ["files", "git", "terminal", "simulator"],
  });
  // No task: no Activity, no Parts; Preview, Logs and Monitor are the project's.
  expect(railIds("coordinator", { parts: true, simulator: true, monitor: true, logs: true })).toEqual({
    task: [],
    project: ["files", "git", "terminal", "preview", "simulator", "logs", "monitor"],
  });
  // The button of what the side shows: its tab and whose, else its tab.
  const { task, project } = railItems("t");
  const all = [...task, ...project];
  expect(railShown(all, "terminal", "task")?.id).toBe("commands");
  expect(railShown(all, "terminal", "project")?.id).toBe("terminal");
  expect(railShown(all, "changes", "project")?.id).toBe("git");
  expect(railShown(all, "preview", "project")?.id).toBe("preview");
  expect(railShown(all, "parts", "task")).toBeNull();
});

it("counts a task's changed files and keeps the window's side", () => {
  const items = [review("r1", { session: "t", files: [change("a.ts"), change("b.ts")] })];
  expect(changeCount(["t"], items)).toBe(2);
  expect(changedSessions(["p", "t", "u"], items)).toEqual(["t"]);
  expect(changeCount(["other"], items)).toBe(0);

  const side = { open: true, tab: "files", scope: "task", width: "full" } as const;
  expect(loadSide()).toBeNull();
  saveSide(side);
  expect(loadSide()).toEqual(side);
  // Half is no width any more: a side kept at Half comes back beside the conversation.
  localStorage.setItem("ovra.side", JSON.stringify({ ...side, width: "half" }));
  expect(loadSide()).toEqual({ ...side, width: "side" });
  localStorage.setItem("ovra.side", JSON.stringify({ ...side, open: "yes" }));
  expect(loadSide()).toBeNull();
  localStorage.setItem("ovra.side", "{");
  expect(loadSide()).toBeNull();
});

it("stays closed until toggled, shows a task's changes with their count, and lays Full over the window without re-laying the slot", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  reviewInbox(transport).items = [review("r1", { session: "t1", files: [change("src/a.ts"), change("src/b.ts")] })];
  agentSessions(transport).byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Export invoices",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t1");
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  expect(target.querySelector("[data-testid=side]")).toBeNull();

  void listCommands()
    .find((c) => c.id === "side.toggle")
    ?.run();
  flushSync();
  const changes = target.querySelector("[data-testid=side-tab-changes]");
  expect(changes?.getAttribute("aria-selected")).toBe("true");
  expect(changes?.textContent).toBe("Changes");
  expect(target.querySelector("[data-testid=review-tab]")).not.toBeNull();
  // One line over it: the open button's name, expand and close; no Task | Project switch.
  expect(target.querySelector("[data-testid=side] .head h2")?.textContent).toBe("Changes");
  expect(target.querySelector("[role=radiogroup]")).toBeNull();
  // The rail says whose: the project's buttons first, in the same place on every page, then the task's.
  const rail = target.querySelector("[data-testid=side-rail]");
  expect(rail?.getAttribute("aria-orientation")).toBe("vertical");
  expect([...(rail?.querySelectorAll("[role=tab]") ?? [])].map((b) => b.textContent)).toEqual([
    "Files",
    "Git",
    "Terminal",
    "Changes",
    "Commands",
    "Preview",
    "Activity",
  ]);
  expect([...(rail?.querySelectorAll(".cap") ?? [])].map((c) => c.textContent)).toEqual(["Project", "Task"]);
  // Each says its name under its icon (round 12, NEW-2), and Commands is not drawn like Terminal.
  expect(rail?.querySelector("[data-testid=side-tab-files] .word")?.textContent).toBe("Files");
  const drawn = (id: string) => rail?.querySelector(`[data-testid=side-tab-${id}] svg`)?.innerHTML;
  expect(drawn("commands")).not.toBe(drawn("terminal"));
  // Each tab opens from the palette by its name (round 12, KEY-3).
  void listCommands()
    .find((c) => c.id === "side.tab.activity")
    ?.run();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, tab: "activity", scope: "task" });
  expect(listCommands().find((c) => c.id === "side.tab.git")?.title).toBe("Git in the side");
  // The project's terminal and the task's commands are one tab of two owners.
  target.querySelector<HTMLButtonElement>("[data-testid=side-tab-terminal]")?.click();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, tab: "terminal", scope: "project" });
  target.querySelector<HTMLButtonElement>("[data-testid=side-tab-commands]")?.click();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, tab: "terminal", scope: "task" });
  // The open one's button closes the side; another one opens it again.
  target.querySelector<HTMLButtonElement>("[data-testid=side-tab-commands]")?.click();
  flushSync();
  expect(target.querySelector("[data-testid=side]")).toBeNull();
  expect(target.querySelector("[data-testid=side-rail]")).not.toBeNull();
  target.querySelector<HTMLButtonElement>("[data-testid=side-tab-changes]")?.click();
  flushSync();

  // No expand button (owner, 2026-12-08): the top bar's part switches and Mod+Shift+Enter make it Full.
  expect(target.querySelector("[data-testid=side-expand]")).toBeNull();
  workspace.setSide({ width: "full" });
  flushSync();
  expect(target.querySelector("[data-testid=side]")).not.toBeNull();
  expect(target.querySelector("[data-testid=side-over]")?.getAttribute("aria-label")).toBe("Export invoices: Changes");
  expect(target.querySelector("[data-testid=side] [data-testid=side-body]")).toBeNull();
  // Its back button says where Esc goes, at Full too.
  workspace.setSide({ width: "full" });
  flushSync();
  expect(target.querySelector("[data-testid=side-over] .head button")?.textContent).toBe("Back to the task");
  // Its key is named once, not read out as part of the name. No aria-modal: what it covers is inert
  // already, and Settings or the palette opened over it must stay in reach.
  expect(target.querySelector("[data-testid=side-over] .head button")?.getAttribute("aria-keyshortcuts")).toBe(
    "Escape",
  );
  expect(target.querySelector("[data-testid=side-over] .head button")?.getAttribute("title")).toBe("Esc");

  workspace.stepBackSide();
  flushSync();
  expect(target.querySelector("[data-testid=side-over]")).toBeNull();
  expect(JSON.parse(localStorage.getItem("ovra.side") ?? "{}")).toMatchObject({ open: true, width: "side" });
  // One side for the window: the Coordinator page shows it as the task left it, on the project, without Activity.
  workspace.setSide({ tab: "activity" });
  workspace.openCoordinator();
  flushSync();
  expect(target.querySelector("[data-testid=side]")).not.toBeNull();
  expect(target.querySelector("[data-testid=side-tab-activity]")).toBeNull();
  expect(target.querySelector("[data-testid=side-tab-files]")?.getAttribute("aria-selected")).toBe("true");
  target.remove();
});

it("takes the focus to the chosen tab, into the overlay and back, covers what lies under Full and gives the focus back on closing", async () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  agentSessions(transport).byId.set("t2", {
    id: "t2",
    project: "p1",
    title: "Export invoices",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t2");
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const opener = target.querySelector<HTMLButtonElement>("[data-testid=centre-side]");
  opener?.focus();
  const focused = () => document.activeElement;
  const settle = async () => {
    flushSync();
    await tick();
  };

  workspace.setSide({ open: true, tab: "files" });
  await settle();
  expect(focused()).toBe(target.querySelector("[data-testid=side-tab-files]"));

  listCommands()
    .find((c) => c.id === "side.expand")
    ?.run();
  await settle();
  const over = target.querySelector("[data-testid=side-over]");
  expect(over?.contains(focused())).toBe(true);
  expect(focused()?.getAttribute("aria-label")).toBe("Hide the side");
  // What the overlay covers is out of reach until it goes.
  expect(opener?.hasAttribute("inert")).toBe(true);
  expect(target.querySelector("[data-testid=side]")?.hasAttribute("inert")).toBe(true);

  workspace.stepBackSide();
  await settle();
  expect(opener?.hasAttribute("inert")).toBe(false);
  expect(focused()?.getAttribute("aria-label")).toBe("Hide the side");
  expect(target.querySelector("[data-testid=side]")?.contains(focused())).toBe(true);

  workspace.stepBackSide();
  await settle();
  expect(focused()).toBe(opener);

  // A side that comes back with another task takes nothing: the person stays where they are.
  workspace.openCoordinator();
  await settle();
  workspace.setSide({ open: true });
  workspace.openTask("t2");
  workspace.setSide({ open: true });
  await settle();
  opener?.focus();
  workspace.openCoordinator();
  await settle();
  workspace.openTask("t2");
  await settle();
  expect(focused()).toBe(opener);
  target.remove();
});

it("gives the focus back to the opener drawn again while the side was open", async () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const workspace = new Workspace();
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const bar = document.createElement("div");
  document.body.append(bar);
  const draw = () => {
    const button = document.createElement("button");
    button.dataset.testid = "review-show-changes";
    button.dataset.need = "review:r1";
    bar.replaceChildren(button);
    return button;
  };
  draw().focus();
  workspace.setSide({ open: true, tab: "changes" });
  flushSync();
  await tick();
  const again = draw();
  workspace.setSide({ open: false });
  flushSync();
  await tick();
  expect(document.activeElement).toBe(again);

  // The bar draws it only once the side has gone: the header holds the focus until then.
  workspace.setSide({ open: true, tab: "changes" });
  flushSync();
  await tick();
  bar.replaceChildren();
  workspace.setSide({ open: false });
  flushSync();
  await tick();
  expect(document.activeElement?.getAttribute("data-testid")).toBe("centre-side");
  const later = draw();
  await new Promise((done) => queueMicrotask(() => done(null)));
  expect(document.activeElement).toBe(later);
  bar.remove();
  target.remove();
});

it("shows a split task's parts by their own names, without a count of nothing, and switches between them", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  reviewInbox(transport).items = [
    review("r1", { session: "w1", files: [change("src/a.ts"), change("src/b.ts")] }),
    review("r2", { session: "w2", files: [] }),
  ];
  const sessions = agentSessions(transport);
  sessions.byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Take in all the feedback",
    status: { state: "idle" },
  } as unknown as SessionInfo);
  for (const [id, name] of [
    ["w1", "feedback-triage"],
    ["w2", "top-bar-ios27"],
  ] as const) {
    sessions.byId.set(id, { id, project: "p1", title: name, status: { state: "idle" } } as unknown as SessionInfo);
    sessions.roles.set(id, { kind: "worker", name, coordinator: "t1" } as never);
  }
  // The title its coordinator gave a part names it; its id is on hover.
  sessions.byId.set("w1", {
    id: "w1",
    project: "p1",
    title: "Sort the feedback",
    named: true,
    status: { state: "idle" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "changes", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();

  const group = "[data-testid=side] [data-testid=agent-switch]";
  const pick = () => target.querySelector<HTMLButtonElement>(`${group} [data-testid=part-pick]`);
  const items = () => [...target.querySelectorAll<HTMLButtonElement>(`${group} [role=menuitemradio]`)];
  // In the side's header, after its title: the agent shown by its own name (the task's title on hover only).
  expect(target.querySelector("[data-testid=side] .head")?.textContent).toContain("Changes");
  expect(pick()?.textContent).toBe("Sort the feedback");
  expect(pick()?.title).toBe("Sort the feedback · Take in all the feedback (feedback-triage)");
  expect(target.querySelector(`${group} [aria-label='Next agent']`)).toBeNull();
  // The name opens every agent with where it stands in words, and "2 files", never a bare count or a "0".
  pick()?.click();
  flushSync();
  expect(items().map((b) => b.querySelector(".name")?.textContent)).toEqual(["Sort the feedback", "top-bar-ios27"]);
  expect(items()[0]?.querySelector(".n")?.textContent).toMatch(/^[A-Z][a-z ]+ · 2 files$/);
  expect(items()[1]?.querySelector(".n")?.textContent).not.toContain("file");
  expect(items().map((b) => b.title)).toEqual([
    "Sort the feedback · Take in all the feedback (feedback-triage)",
    "top-bar-ios27 · Take in all the feedback",
  ]);
  expect(items().map((b) => b.getAttribute("aria-checked"))).toEqual(["true", "false"]);
  items()[1]?.click();
  flushSync();
  expect([pick()?.textContent, items().length]).toEqual(["top-bar-ios27", 0]);
  target.remove();
});

it("lists the commands of the part picked on Parts or Changes on the Terminal tab, or the whole task's", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const sessions = agentSessions(transport);
  sessions.byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Ship it",
    status: { state: "idle" },
  } as unknown as SessionInfo);
  for (const [id, command] of [
    ["w1", "cargo test"],
    ["w2", "pnpm build"],
  ] as const) {
    sessions.byId.set(id, { id, project: "p1", title: id, status: { state: "idle" } } as unknown as SessionInfo);
    sessions.roles.set(id, { kind: "worker", name: id, coordinator: "t1" } as never);
    sessions.transcripts.set(id, [{ kind: "tool_use", id: `${id}-a`, name: "Bash", input: { command } }]);
  }
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "terminal", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();

  const listed = () => target.querySelector("[data-testid=agent-commands]")?.textContent ?? "";
  const pick = () => target.querySelector<HTMLButtonElement>("[data-testid=agent-switch] [data-testid=part-pick]");
  const items = () => [
    ...target.querySelectorAll<HTMLButtonElement>("[role=menu][aria-label='Commands of'] [role=menuitemradio]"),
  ];
  expect([listed().includes("cargo test"), listed().includes("pnpm build")]).toEqual([true, true]);
  expect(pick()?.textContent).toBe("All agents");
  // The part picked elsewhere (Parts, Changes) is the one the Terminal shows.
  sidePick.part = "w2";
  flushSync();
  expect([listed().includes("cargo test"), listed().includes("pnpm build")]).toEqual([false, true]);
  expect(pick()?.textContent).toBe("w2");
  // "All agents", first in the menu, shows the whole task's commands.
  pick()?.click();
  flushSync();
  expect(items().map((b) => [b.querySelector(".name")?.textContent, b.getAttribute("aria-checked")])).toEqual([
    ["All agents", "false"],
    ["w1", "false"],
    ["w2", "true"],
  ]);
  items()[0]?.click();
  flushSync();
  expect([sidePick.part, listed().includes("cargo test")]).toEqual([null, true]);
  target.remove();
});

it("puts a task's finished parts last", () => {
  const words = { a: "no-changes", b: "working", c: "kept", d: "wants-approval", e: "stopped", f: "failed" } as const;
  const wordOf = (id: string) => words[id as keyof typeof words];
  const parts = ["a", "b", "c", "d", "e", "f"];
  // A stopped part folds too, as on the task list; a failed one stays out.
  expect(foldParts(parts, wordOf)).toEqual({ live: ["b", "d", "f"], done: ["a", "c", "e"] });
});

it("says what an agent's turning ring waits for once its turn ended, over its reply box and on hover", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const sessions = agentSessions(transport);
  sessions.byId.set("t1", { id: "t1", project: "p1", title: "Port the waves", status: { state: "idle" } } as never);
  const job = { id: "ovra-run-2", description: "Build the after export", kind: "command", started_ms: Date.now() };
  sessions.byId.set("w1", {
    id: "w1",
    project: "p1",
    title: "Smooth the waves",
    status: { state: "idle" },
    background: [job],
  } as never);
  sessions.roles.set("w1", { kind: "worker", name: "waves", coordinator: "t1", task: "k1" } as never);
  sessions.roles.set("t1", { kind: "coordinator", task: "k1" } as never);
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "parts", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  expect(target.querySelector("[data-testid=part-chat] [data-testid=task-background]")?.textContent).toContain(
    "Build the after export",
  );
  expect(target.querySelector("[data-testid=agent-switch] [data-testid=part-pick]")?.getAttribute("title")).toContain(
    'Waiting for "Build the after export"',
  );
});

it("shows one agent on the Agents tab: the one picked, else the one that waits first; no list, no All agents", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const sessions = agentSessions(transport);
  sessions.byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Split the parser",
    status: { state: "working" },
  } as never);
  for (const [id, name, state] of [
    ["w0", "reader", "idle"],
    ["w1", "lexer", "working"],
    ["w2", "tests", "working"],
  ] as const) {
    sessions.byId.set(id, { id, project: "p1", title: name, status: { state } } as never);
    sessions.roles.set(id, { kind: "worker", name, coordinator: "t1", task: "k1" } as never);
  }
  sessions.roles.set("t1", { kind: "coordinator", task: "k1" } as never);
  approvalQueue(transport).pending = [
    { id: "q1", session: "w2", project: "p1", tool: "Bash", input: { command: "ls" }, title: null },
  ];
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "parts", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();

  const tabs = [...target.querySelectorAll("[role=tab]")].map((t) => t.getAttribute("data-testid"));
  // The task's group starts with Agents, under the project's group (Files, Git, Terminal).
  expect(tabs[3]).toBe("side-tab-parts");
  expect(target.querySelector("[data-testid=side-tab-parts] .warm-dot")).not.toBeNull();
  // No agent picked: the one that waits for the person shows, not a list (the list is under the task on the left).
  const pick = () => target.querySelector<HTMLButtonElement>("[data-testid=agent-switch] [data-testid=part-pick]");
  expect(target.querySelector("[data-testid=part-chat]")).not.toBeNull();
  expect(target.querySelector("[data-testid=part-row]")).toBeNull();
  expect(target.querySelector("[data-testid=parts-back]")).toBeNull();
  expect(pick()?.textContent).toBe("tests");
  expect(workspace.selected).toBe("t1");
  // The header's menu picks another; it has no "All agents".
  pick()?.click();
  flushSync();
  const items = () => [
    ...target.querySelectorAll<HTMLButtonElement>("[role=menu][aria-label=Agents] [role=menuitemradio]"),
  ];
  expect(items().map((i) => i.querySelector(".name")?.textContent)).toEqual(["reader", "lexer", "tests"]);
  items()[1]?.click();
  flushSync();
  expect([sidePick.part, pick()?.textContent]).toEqual(["w1", "lexer"]);
  // Agents on the rail over its agent closes the side, as every tab's button does.
  const agentsTab = () => target.querySelector<HTMLButtonElement>("[data-testid=side-tab-parts]");
  expect(agentsTab()?.getAttribute("title")).toBeNull();
  agentsTab()?.click();
  flushSync();
  expect(workspace.side.open).toBe(false);
  workspace.setSide({ open: true, tab: "parts", scope: "task" });
  flushSync();
  // Once nothing waits, the Agents button counts who works instead of the warm dot.
  approvalQueue(transport).pending = [];
  flushSync();
  expect(target.querySelector("[data-testid=side-tab-parts] .warm-dot")).toBeNull();
  expect(target.querySelector("[data-testid=agents-working]")?.textContent).toBe("2");
  // A part that failed is its coordinator's to handle: no red dot, the count stays.
  sessions.byId.set("w0", { id: "w0", project: "p1", title: "reader", status: { state: "failed" } } as never);
  flushSync();
  expect(target.querySelector("[data-testid=side-tab-parts] .warm-dot")).toBeNull();
  expect(target.querySelector("[data-testid=side-tab-parts]")?.textContent).toContain("2 agents working");
  // The Coordinator page has no parts of its own.
  expect(railItems("coordinator", { parts: true }).project.map((t) => t.id)).not.toContain("parts");
  target.remove();
});

it("says how to get a task's preview when the project has no dev server, and takes the person there", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  agentSessions(transport).byId.set("t3", {
    id: "t3",
    project: "p1",
    title: "Export invoices",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t3");
  workspace.setSide({ open: true, tab: "preview", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();

  const none = target.querySelector("[data-testid=preview-none]");
  // The button says it; no heading above it says it again.
  expect(none?.querySelector("h3")).toBeNull();
  expect(none?.querySelector("button")?.textContent).toBe("Set up a dev server");
  none?.querySelector<HTMLButtonElement>("button")?.click();
  flushSync();
  expect(workspace.side.scope).toBe("project");
  target.remove();
});

it("widens and narrows on its key, opens a task's changes Full on their first file and keeps the pick for the next Show changes", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  reviewInbox(transport).items = [
    review("r1", { session: "wide-t4", files: [change("src/a.ts"), change("src/b.ts")] }),
  ];
  agentSessions(transport).byId.set("wide-t4", {
    id: "wide-t4",
    project: "p1",
    title: "Export invoices",
    status: { state: "idle" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("wide-t4");
  workspace.setSide({ open: true, tab: "changes", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const expand = () =>
    void listCommands()
      .find((c) => c.id === "side.expand")
      ?.run();

  expand();
  flushSync();
  expect(workspace.side.width).toBe("full");
  // Full is where the diff has room: it begins on the first file, not on the summary.
  const opened = openReview(reviewInbox(transport), "wide-t4", () => []);
  expect(opened.file?.file.path).toBe("src/a.ts");
  opened.close();
  // In a wide window changes open beside the conversation, until the person widened them.
  expect(changesWidth()).toBe("full");
  expand();
  flushSync();
  expect(workspace.side.width).toBe("side");
  expect(changesWidth()).toBe("side");
  // A closed side opens Full on the key.
  workspace.setSide({ open: false });
  expand();
  flushSync();
  expect(workspace.side).toMatchObject({ open: true, width: "full" });
  target.remove();
});

it("opens Preview on the server an agent shows in the open task, without taking the focus", async () => {
  const listeners: ((event: CoreEvent) => void)[] = [];
  const opened: string[] = [];
  const server = {
    id: "srv1",
    project: "p1",
    name: "web",
    work_dir: null,
    status: { state: "ready" },
    generation: 1,
    port: 5173,
    started_by: { kind: "agent", session: "t5" },
  };
  const transport: Transport = {
    call: ((request: { method: string; params: { url?: string } }) => {
      if (request.method === "servers.list")
        return Promise.resolve({
          data: { definitions: [], servers: [server], error: null },
        });
      if (request.method === "browser.open") {
        opened.push(request.params.url ?? "");
        return new Promise(() => {});
      }
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => {
      listeners.push(listener);
      return () => listeners.splice(listeners.indexOf(listener), 1);
    },
  };
  agentSessions(transport).byId.set("t5", {
    id: "t5",
    project: "p1",
    title: "Landing page",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.project = {
    id: "p1",
    name: "site",
    root: "/p1",
  } as unknown as Workspace["project"];
  workspace.openTask("t5");
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const outside = document.createElement("button");
  document.body.append(outside);
  outside.focus();

  const emit = (event: CoreEvent) => {
    for (const listener of [...listeners]) listener(event);
  };
  emit({
    type: "orchestration.show",
    data: {
      project: "p1",
      target: { kind: "server", id: "srv1", session: "t9" },
    },
  });
  flushSync();
  expect(workspace.side.open).toBe(false);

  emit({
    type: "orchestration.show",
    data: {
      project: "p1",
      target: { kind: "server", id: "srv1", session: "t5" },
    },
  });
  flushSync();
  expect(workspace.side).toMatchObject({
    open: true,
    tab: "preview",
    scope: "task",
  });
  for (let i = 0; i < 5 && opened.length === 0; i++) await tick();
  flushSync();
  expect(opened).toEqual(["http://localhost:5173/"]);
  expect(document.activeElement).toBe(outside);
  outside.remove();
  target.remove();
});

it("shows the task's first ready server once when the person opens Preview, and leaves an open side to the person", async () => {
  const listeners: ((event: CoreEvent) => void)[] = [];
  const opened: string[] = [];
  const server = (id: string, port: number) => ({
    id,
    project: "p1",
    name: id,
    work_dir: null,
    status: { state: "ready" },
    generation: 1,
    port,
    started_by: { kind: "agent", session: "t6" },
  });
  const transport: Transport = {
    call: ((request: { method: string; params: { url?: string } }) => {
      if (request.method === "servers.list")
        return Promise.resolve({
          data: { definitions: [], servers: [server("srv7", 3000), server("srv8", 4000)], error: null },
        });
      if (request.method === "browser.open") opened.push(request.params.url ?? "");
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => {
      listeners.push(listener);
      return () => listeners.splice(listeners.indexOf(listener), 1);
    },
  };
  agentSessions(transport).byId.set("t6", {
    id: "t6",
    project: "p1",
    title: "Pricing page",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "site", root: "/p1" } as unknown as Workspace["project"];
  workspace.openTask("t6");
  workspace.setSide({ open: true, tab: "preview", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  for (let i = 0; i < 5; i++) await tick();
  flushSync();
  expect(opened).toEqual(["http://localhost:3000/"]);

  // On another tab the side stays where the person left it.
  workspace.setSide({ tab: "terminal" });
  flushSync();
  for (const listener of [...listeners])
    listener({
      type: "orchestration.show",
      data: { project: "p1", target: { kind: "server", id: "srv8", session: "t6" } },
    });
  flushSync();
  expect(workspace.side.tab).toBe("terminal");
  target.remove();
});

async function hostFrame(extra: Partial<Transport> = {}) {
  const calls: { method: string; params: { url?: string } }[] = [];
  const server = {
    id: "srv9",
    project: "p1",
    name: "web",
    work_dir: null,
    status: { state: "ready" },
    generation: 1,
    port: 5173,
    started_by: { kind: "agent", session: "t7" },
    host_url: "http://localhost:5173/",
  };
  const transport: Transport = {
    call: ((request: { method: string; params: { url?: string } }) => {
      calls.push(request);
      if (request.method === "servers.list")
        return Promise.resolve({ data: { definitions: [], servers: [server], error: null } });
      if (request.method === "open.url") return Promise.resolve({ data: {} });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
    ...extra,
  };
  agentSessions(transport).byId.set("t7", {
    id: "t7",
    project: "p1",
    title: "Hero section",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t7");
  workspace.setSide({ open: true, tab: "preview", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  for (let i = 0; i < 5; i++) await tick();
  flushSync();
  const button = (text: string) =>
    [...target.querySelectorAll<HTMLButtonElement>("[data-testid=host-frame] button")].find(
      (b) => b.textContent === text,
    );
  return { calls, target, button };
}

it("shows a server that runs on this computer in a frame, with Open in browser, and no agent browser", async () => {
  const { calls, target, button } = await hostFrame();
  const frame = target.querySelector<HTMLIFrameElement>("[data-testid=host-frame] iframe");
  expect(frame?.getAttribute("src")).toBe("http://localhost:5173/");
  expect(frame?.getAttribute("sandbox")).not.toContain("allow-top-navigation");
  expect(button("New window")).toBeUndefined();
  button("Open in browser")?.click();
  await tick();
  const asked = calls.filter((c) => c.method === "open.url" || c.method.startsWith("browser."));
  expect(asked.map((c) => [c.method, c.params?.url])).toEqual([["open.url", "http://localhost:5173/"]]);
  target.remove();
});

it("opens a server on this computer in a window of its own in the app, saying why when it cannot", async () => {
  const opened: string[] = [];
  let refuse = false;
  const { target, button } = await hostFrame({
    openPreview: async (url: string) => {
      if (refuse) throw new Error("Ovra opens only dev servers on this computer in a window.");
      opened.push(url);
    },
  });
  button("New window")?.click();
  await tick();
  expect(opened).toEqual(["http://localhost:5173/"]);
  refuse = true;
  button("New window")?.click();
  await tick();
  await tick();
  expect(target.querySelector("[data-testid=host-frame] [role=alert]")?.textContent).toContain("dev servers");
  target.remove();
});

it("shows a page the task made without a server, from its copy, and Point at fills the reply box", async () => {
  const calls: { method: string; params: Record<string, unknown> }[] = [];
  const transport: Transport = {
    call: ((request: { method: string; params: Record<string, unknown> }) => {
      calls.push(request);
      if (request.method === "servers.list")
        return Promise.resolve({ data: { definitions: [], servers: [], error: null } });
      if (request.method === "servers.page")
        return Promise.resolve({ data: { url: `http://localhost:4100/tok/${request.params.path}`, scripts: true } });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  agentSessions(transport).byId.set("t8", {
    id: "t8",
    project: "p1",
    title: "Slides",
    mode: "isolated",
    status: { state: "working" },
  } as unknown as SessionInfo);
  reviewInbox(transport).items = [
    review("r8", {
      session: "t8",
      mode: "isolated",
      files: [change("site/app.js"), change("site/index.html", { kind: "added" })],
    }),
  ];
  const workspace = new Workspace();
  workspace.openTask("t8");
  workspace.setSide({ open: true, tab: "preview", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  for (let i = 0; i < 5; i++) await tick();
  flushSync();
  expect(calls.filter((c) => c.method === "servers.page").map((c) => c.params)).toEqual([
    { project: "p1", work_dir: "t8", path: "site/index.html" },
  ]);
  const frame = target.querySelector<HTMLIFrameElement>("[data-testid=host-frame] iframe");
  expect(frame?.getAttribute("src")).toBe("http://localhost:4100/tok/site/index.html");
  expect(target.querySelector("[data-testid=preview-none]")).toBeNull();

  const point = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=host-frame] button")].find(
    (b) => b.textContent === "Point at",
  );
  // A page cannot fill the reply box unasked.
  const picked = { ovra: "picked", pick: { selector: "section#s2 > h2", text: "How it works" } };
  const own = { data: picked, origin: "http://localhost:4100", source: frame?.contentWindow };
  window.dispatchEvent(new MessageEvent("message", own));
  expect(browserPicks(transport).asks.has("t8")).toBe(false);
  point?.click();
  flushSync();
  expect(point?.getAttribute("aria-pressed")).toBe("true");
  // Only the frame's own page, from its own origin, is heard.
  window.dispatchEvent(new MessageEvent("message", { data: picked, origin: "http://localhost:4100" }));
  expect(browserPicks(transport).asks.has("t8")).toBe(false);
  window.dispatchEvent(
    new MessageEvent("message", { data: picked, origin: "http://localhost:4100", source: frame?.contentWindow }),
  );
  flushSync();
  expect(browserPicks(transport).takeAsk("t8")).toBe(
    'On the page site/index.html, this element: `section#s2 > h2` ("How it works")\n',
  );
  expect(point?.getAttribute("aria-pressed")).toBe("false");
  target.remove();
});

it("under a sandbox shows a task's page without scripts, in the app only", async () => {
  for (const app_ of [true, false]) {
    const transport: Transport = {
      call: ((request: { method: string; params: Record<string, unknown> }) => {
        if (request.method === "servers.list")
          return Promise.resolve({ data: { definitions: [], servers: [], error: null } });
        if (request.method === "servers.page")
          return Promise.resolve({ data: { url: "http://localhost:4101/tok/index.html", scripts: false } });
        return new Promise(() => {});
      }) as unknown as Transport["call"],
      onEvent: () => () => {},
      ...(app_ ? { openPreview: async () => {} } : {}),
    };
    agentSessions(transport).byId.set("t9", {
      id: "t9",
      project: "p1",
      title: "Page",
      mode: "direct",
      status: { state: "working" },
    } as unknown as SessionInfo);
    reviewInbox(transport).items = [review("r9", { session: "t9", files: [change("index.html")] })];
    const workspace = new Workspace();
    workspace.openTask("t9");
    workspace.setSide({ open: true, tab: "preview", scope: "task" });
    const target = document.createElement("div");
    document.body.append(target);
    app = mount(TestHost, { target, props: { transport, workspace } });
    for (let i = 0; i < 5; i++) await tick();
    flushSync();
    const host = target.querySelector("[data-testid=host-frame]");
    const buttons = [...(host?.querySelectorAll("button") ?? [])].map((b) => b.textContent);
    expect(buttons).toEqual(["Reload"]);
    expect(host?.querySelector("iframe")?.getAttribute("sandbox") ?? null).toBe(app_ ? "" : null);
    unmount(app);
    target.remove();
  }
});

it("reads nothing of a closed side when the simulators' answer comes after it went", async () => {
  let answer: (value: unknown) => void = () => {};
  const transport: Transport = {
    call: ((request: { method: string }) =>
      request.method === "simulator.status"
        ? new Promise((resolve) => {
            answer = resolve;
          })
        : new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo" } as Workspace["project"];
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  void listCommands()
    .find((c) => c.id === "side.toggle")
    ?.run();
  flushSync();
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  try {
    unmount(app);
    app = null;
    answer({ type: "simulator.status", data: { available: false, devices: [] } });
    await tick();
    await tick();
    expect(warn.mock.calls.flat().join(" ")).not.toContain("derived_inert");
  } finally {
    warn.mockRestore();
    target.remove();
  }
});

it("shows a terminal the task's agent types into before its commands, and its commands on press", async () => {
  const listeners = new Set<(event: CoreEvent) => void>();
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  agentSessions(transport).byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Try the REPL",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t1");
  workspace.setSide({ open: true, tab: "terminal", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const pane = () => target.querySelector("[data-testid=agent-terminal]");
  expect(pane()).toBeNull();

  const terminal = { id: "x1", session: "t1", project: "p1", description: "Python", command: "python3", taken: false };
  for (const listener of listeners) listener({ type: "terminals.agents", data: { terminals: [terminal] } });
  flushSync();
  expect(pane()?.textContent).toContain("Take over");
  const press = (label: string) =>
    [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === label)?.click();
  press("Commands");
  flushSync();
  expect(pane()).toBeNull();
  // The task's agent goes on working: Commands stays.
  agentSessions(transport).byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Try the REPL",
    status: { state: "idle" },
  } as unknown as SessionInfo);
  flushSync();
  expect(pane()).toBeNull();
  expect(target.querySelector("[data-testid=agent-commands]")).not.toBeNull();
  press("Agent terminals");
  flushSync();
  expect(pane()).not.toBeNull();
  await tick();
  target.remove();
});

it("hides the rail buttons the person unchecks, never the last one, and still shows a hidden one something opens", () => {
  const { task, project } = railItems("t", { logs: true });
  const all = [...task, ...project];
  const ids = (tabs: { id: string }[]) => tabs.map((t) => t.id);
  expect(ids(shownTabs(all, ["files", "logs", "git"], "changes"))).toEqual([
    "changes",
    "commands",
    "preview",
    "activity",
    "terminal",
  ]);
  // An agent opened Preview: it shows while open.
  expect(ids(shownTabs(all, ["preview"], "preview"))).toContain("preview");
  // Everything of this place hidden: the open one stays, else the first.
  expect(ids(shownTabs(all, ids(all) as never, "files"))).toEqual(["files"]);
  expect(ids(shownTabs(all, ids(all) as never, null))).toEqual(["changes"]);
  const choices = tabChoices(all, ["changes", "commands", "preview", "activity", "files", "git", "terminal"]);
  expect(choices.find((c) => c.id === "logs")).toMatchObject({
    shown: true,
    locked: true,
  });
  expect(choices.find((c) => c.id === "files")).toMatchObject({
    shown: false,
    locked: false,
  });

  // Kept across reloads; unreadable storage shows every tab.
  const kept = new Map<string, string>();
  const storage = {
    getItem: (k: string) => kept.get(k) ?? null,
    setItem: (k: string, v: string) => kept.set(k, v),
  };
  new HiddenTabs(storage).toggle("terminal");
  expect(new HiddenTabs(storage).ids).toEqual(["terminal"]);
  kept.set("ovra.side.hidden", "{");
  expect(new HiddenTabs(storage).ids).toEqual([]);
});

it("names its panel by the rail button that shows it, Git and Commands too", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  agentSessions(transport).byId.set("t3", {
    id: "t3",
    project: "p1",
    title: "Fix login",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t3");
  workspace.setSide({ open: true, tab: "changes", scope: "project" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const name = () => {
    const panel = target.querySelector("[role=tabpanel]");
    return document.getElementById(panel?.getAttribute("aria-labelledby") ?? "")?.textContent?.trim();
  };
  expect(name()).toBe("Git");
  workspace.setSide({ tab: "terminal", scope: "task" });
  flushSync();
  expect(name()).toBe("Commands");
  target.remove();
});

it("chooses its buttons from a right-click on the rail", () => {
  const transport: Transport = {
    call: (() => new Promise(() => {})) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  agentSessions(transport).byId.set("t2", {
    id: "t2",
    project: "p1",
    title: "Fix login",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.openTask("t2");
  workspace.setSide({ open: true, tab: "changes", scope: "task" });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  flushSync();
  const strip = () =>
    [...target.querySelectorAll("[data-testid=side-rail] [role=tab]")].map((t) =>
      t.getAttribute("data-testid")?.replace("side-tab-", ""),
    );

  target.querySelector("[data-testid=side-rail]")?.dispatchEvent(
    new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
      clientX: 5,
      clientY: 5,
    }),
  );
  const entries = () => (contextMenu.open?.entries ?? []).filter((e) => e !== "separator");
  expect(entries().map((e) => `${e.label}${e.checked ? " ✓" : ""}`)).toEqual([
    "Files ✓",
    "Git ✓",
    "Terminal ✓",
    "Changes ✓",
    "Commands ✓",
    "Preview ✓",
    "Activity ✓",
  ]);
  void entries()
    .find((e) => e.label === "Preview")
    ?.run();
  closeContextMenu(false);
  flushSync();
  expect(strip()).not.toContain("preview");
  // Something opens Preview: it shows while it is open, and goes when the person leaves it.
  workspace.setSide({ tab: "preview" });
  flushSync();
  expect(strip()).toContain("preview");
  workspace.setSide({ tab: "files" });
  flushSync();
  expect(strip()).not.toContain("preview");
  hiddenTabs.toggle("preview");
  target.remove();
});

it("marks the rail quietly: what runs at the edge, new changes and a stopped merge at the corner, none on the open tab", async () => {
  terminalProjects.set("term1", "p1");
  terminalProjects.set("term2", "p2");
  const listeners: ((event: CoreEvent) => void)[] = [];
  const answers: Record<string, unknown> = {
    "git.status": { type: "git.status", data: { operation: "merge" } },
    "projects.list": { data: [{ id: "p1", name: "site" }] },
    "servers.overview": {
      data: {
        servers: [
          {
            id: "s1",
            project: "p1",
            name: "web",
            work_dir: "t1",
            status: { state: "ready" },
            generation: 1,
            port: 5173,
            started_by: { kind: "person" },
          },
        ],
      },
    },
    "terminals.commands": { data: { commands: [{ id: "term2", line: "npm run dev", since_ms: 1 }] } },
    "simulator.status": { data: { uses: [{ device: "d1" }], devices: [], available: true, mobile: true } },
  };
  const transport: Transport = {
    call: ((request: { method: string }) =>
      request.method in answers
        ? Promise.resolve(answers[request.method])
        : new Promise(() => {})) as unknown as Transport["call"],
    onEvent: (listener) => {
      listeners.push(listener);
      return () => listeners.splice(listeners.indexOf(listener), 1);
    },
  };
  const inbox = reviewInbox(transport);
  inbox.project = "p1";
  inbox.items = [review("r1", { session: "t1", project: "p1", files: [change("src/a.ts")] })];
  agentSessions(transport).byId.set("t1", {
    id: "t1",
    project: "p1",
    title: "Landing page",
    status: { state: "working" },
  } as unknown as SessionInfo);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "site", root: "/p1" } as unknown as Workspace["project"];
  workspace.openTask("t1");
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TestHost, { target, props: { transport, workspace } });
  const marks = () =>
    Object.fromEntries(
      [...target.querySelectorAll<HTMLElement>("[data-mark]")].map((m) => [
        m.dataset.testid?.replace("side-mark-", ""),
        m.dataset.mark,
      ]),
    );
  await vi.waitFor(() => expect(marks()).toEqual({ git: "waits", preview: "live", simulator: "live" }), {
    timeout: 300,
    interval: 5,
  });
  // Read out after the name; the terminal of another project marks nothing here.
  expect(target.querySelector("[data-testid=side-tab-git]")?.textContent).toBe("Git, a merge waits to be finished");

  // Changes that came while the person did not look are new; the command of this project's terminal runs.
  inbox.items = [review("r1", { session: "t1", project: "p1", files: [change("src/a.ts"), change("src/b.ts")] })];
  for (const l of listeners)
    l({ type: "terminals.command", data: { id: "term1", command: { line: "just e2e", since_ms: 2 } } });
  flushSync();
  expect(marks()).toMatchObject({ changes: "new", terminal: "live" });

  // Opening Changes shows them: its mark goes, and stays gone once the side closes again.
  (target.querySelector("[data-testid=side-tab-changes]") as HTMLElement).click();
  flushSync();
  expect(marks().changes).toBeUndefined();
  (target.querySelector("[data-testid=side-tab-changes]") as HTMLElement).click();
  flushSync();
  expect(target.querySelector("[data-testid=side]")).toBeNull();
  expect(marks().changes).toBeUndefined();
  expect(marks().preview).toBe("live");
});
