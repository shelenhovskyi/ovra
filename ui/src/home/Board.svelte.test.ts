import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { review } from "../inbox/fake-review";
import { listCommands } from "../keys/commands";
import { closeContextMenu, contextMenu } from "../menu/context-menu.svelte";
import { searchExtras } from "../palette/extras";
import { sheetKey, sheetMemory } from "../sheet/memory.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

// jsdom has no layout: the Coordinator field's height never changes there.
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);

afterEach(() => {
  if (app) unmount(app);
  app = null;
  closeContextMenu();
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

const names = (column: string) =>
  [...target.querySelectorAll(`[data-column="${column}"] [data-card] .title`)].map((e) => e.textContent);

it("draws three columns, opens a card, walks a column by keys and settles an answered card in place", async () => {
  // Other files may leave sessions of p1 archived in this browser.
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Add a health check", { state: "working" });
  core.addSession("p1", "Bump the lockfile", { state: "waiting_for_approval" });
  core.pending.push({
    id: "q1",
    session: "s3",
    project: "p1",
    tool: "Bash",
    input: { command: "pnpm i" },
    title: null,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  expect([...target.querySelectorAll(".board-host > section h2")].map((h) => h.textContent)).toEqual([
    "Needs you",
    "Working",
    "Finished",
  ]);
  expect(names("needs")).toEqual(["Bump the lockfile"]);
  expect(names("working")).toEqual(["Fix the login form", "Add a health check"]);
  // Next finds the waiting card; the count is the one list's.
  expect(target.querySelector('[data-need-lead="s3"]')?.textContent).toContain("Bump the lockfile");
  expect(target.querySelector('[data-column="needs"] .count')?.textContent).toBe("1");
  expect(target.querySelector('[data-column="working"] .agents')?.textContent).toBe("0 of 3 agents");

  // Arrows move inside a column; one card per column is in the Tab order.
  const working = [...target.querySelectorAll<HTMLElement>('[data-column="working"] [data-card]')];
  expect(working.map((c) => c.tabIndex)).toEqual([0, -1]);
  working[0]?.focus();
  working[0]?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  flushSync();
  expect(document.activeElement).toBe(working[1]);
  expect(working.map((c) => c.tabIndex)).toEqual([-1, 0]);

  // The menu of a working card offers Stop, not Archive.
  working[1]?.dispatchEvent(new KeyboardEvent("keydown", { code: "F10", shiftKey: true, bubbles: true }));
  flushSync();
  expect(contextMenu.open?.entries.map((e) => (e === "separator" ? e : e.label))).toEqual(["Open", "Rename", "Stop"]);

  // Rename edits the name in the card's place; Enter saves it and goes back to the card.
  const entry = contextMenu.open?.entries.find((e) => e !== "separator" && e.label === "Rename");
  closeContextMenu();
  if (entry && entry !== "separator") void entry.run();
  flushSync();
  const name = target.querySelector<HTMLInputElement>("input[aria-label='Task name']");
  expect(document.activeElement).toBe(name);
  if (!name) throw new Error("no name field");
  name.value = "  Add a health check endpoint  ";
  name.dispatchEvent(new Event("input", { bubbles: true }));
  name.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("agents.rename").at(-1)?.params).toEqual({ session: "s2", title: "Add a health check endpoint" });
  expect(names("working")).toEqual(["Fix the login form", "Add a health check endpoint"]);
  expect(document.activeElement?.getAttribute("data-card")).toBe("s2");

  // Opening the waiting card: the sheet holds the board, so the answer settles it in place.
  // A frame is drawn at once here.
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => {
    frame(0);
    return 0;
  });
  target.querySelector<HTMLElement>('[data-column="needs"] [data-card]')?.click();
  flushSync();
  vi.unstubAllGlobals();
  // The card is marked at once; its sheet opens once that frame is drawn.
  expect(target.querySelector('[data-column="needs"] [data-card]')?.getAttribute("aria-current")).toBe("true");
  await vi.waitFor(() => expect(workspace.place.sheet).toEqual({ kind: "task", session: "s3", tab: "conversation" }));
  core.pending = [];
  core.emit({ type: "permissions.resolved", data: { id: "q1", decision: "allow" } });
  core.status("s3", { state: "working" });
  await settle();
  expect(names("needs")).toEqual(["Bump the lockfile"]);
  expect(target.querySelector('[data-column="needs"] .card')?.classList.contains("settled")).toBe(true);
  expect(target.querySelector('[data-column="needs"] .count')).toBeNull();
  expect(target.querySelector('[data-column="needs"] .line')?.textContent).toBe(
    "Answered · moves to Working when you leave",
  );

  workspace.closeSheet();
  await settle();
  expect(names("needs")).toEqual([]);
  expect(names("working")).toEqual(["Fix the login form", "Add a health check endpoint", "Bump the lockfile"]);

  // Earlier tasks from the palette, as Agent history was.
  await listCommands()
    .find((c) => c.id === "agents.history")
    ?.run();
  expect(workspace.place.sheet).toEqual({ kind: "earlier" });
});

it("leads from one line in Needs you to the project's trust card, which opens there", async () => {
  const core = new FakeAgentCore();
  core.config = { fingerprint: "f1", items: [{ path: ".claude/settings.json", kind: "hooks", entries: ["echo hi"] }] };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const needs = () => target.querySelector('[data-column="needs"]');
  const line = needs()?.querySelector("[data-testid=project-trust-line]");
  expect(line?.textContent).toContain("not trusted, so Claude runs without them");
  expect(needs()?.querySelector("[data-testid=project-trust]")).toBeNull();
  line?.querySelector("button")?.click();
  await settle();
  expect(needs()?.querySelector("[data-testid=project-trust]")).not.toBeNull();
  expect(needs()?.querySelector("[data-testid=project-trust-line]")).toBeNull();
});

it("gives Search or run its tasks and sends typed text to the open task, queued while it works", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login form", { state: "working" });
  core.addSession("p1", "Add a health check", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const extras = searchExtras();
  expect(extras?.entries().map((e) => `${e.label} · ${e.detail}`)).toEqual([
    "Fix the login form · Working",
    "Add a health check · Finished",
  ]);
  expect(extras?.forText("hi").map((e) => e.category)).toEqual(["New task"]);

  workspace.openSheet({ kind: "task", session: "s2", tab: "conversation" });
  await settle();
  const send = extras?.forText("also add a test").find((e) => e.id === "ask:send");
  expect(send?.detail).toBe('to "Add a health check"');
  await send?.run();
  expect(core.sent("agents.send").at(-1)?.params).toMatchObject({ session: "s2", text: "also add a test" });

  workspace.openSheet({ kind: "task", session: "s1", tab: "conversation" });
  await settle();
  await extras
    ?.forText("then the docs")
    .find((e) => e.id === "ask:send")
    ?.run();
  expect(core.sent("agents.queue").at(-1)?.params).toMatchObject({ session: "s1", text: "then the docs" });
});

it("archives finished tasks on their own by age, all at once by Archive all, and Undo brings them back", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const old = core.addSession("p1", "Old finished", { state: "idle" });
  old.status_since_ms = Date.now() - 3 * 24 * 3_600_000;
  old.active_ms = old.status_since_ms;
  // Stopped long ago: it may be resumed, so it stays.
  const stopped = core.addSession("p1", "Old stopped", { state: "stopped" });
  stopped.status_since_ms = old.status_since_ms;
  core.reviews = [review("r1", { session: old.id, state: "approved", ready_ms: old.status_since_ms })];
  const fresh = core.addSession("p1", "Fresh finished", { state: "idle" });
  fresh.status_since_ms = Date.now() - 60_000;
  const other = core.addSession("p1", "Another finished", { state: "idle" });
  other.status_since_ms = Date.now() - 120_000;
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  await settle();

  // Kept a day ago and more: it goes to Earlier tasks; the rest stay.
  expect(names("finished").sort()).toEqual(["Another finished", "Fresh finished", "Old stopped"]);

  target.querySelector<HTMLElement>('[data-column="finished"] .archive')?.click();
  await settle();
  expect(names("finished")).toEqual([]);
  expect(target.textContent).toContain("Archived 3 tasks. They are in Earlier tasks.");

  [...target.querySelectorAll<HTMLButtonElement>("button")].find((b) => b.textContent?.trim() === "Undo")?.click();
  await settle();
  expect(names("finished").sort()).toEqual(["Another finished", "Fresh finished", "Old stopped"]);
});

it("opens the new-task field as a dialog over a sheet that hides the board, and keeps the sheet", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  workspace.openSheet({ kind: "code" });
  sheetMemory.set(sheetKey({ kind: "code" }), { wide: true });
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  listCommands()
    .find((c) => c.id === "agents.new_session")
    ?.run();
  await settle();
  const dialog = target.querySelector<HTMLElement>('[role="dialog"][aria-label="New task"]');
  expect(dialog?.querySelector("textarea")).toBe(document.activeElement);
  expect(sheetMemory.of(sheetKey({ kind: "code" })).wide).toBe(true);

  dialog?.querySelectorAll<HTMLButtonElement>("button").forEach((b) => {
    if (b.textContent === "Close") b.click();
  });
  await settle();
  expect(target.querySelector('[role="dialog"][aria-label="New task"]')).toBeNull();
  sheetMemory.set(sheetKey({ kind: "code" }), { wide: false });
});
