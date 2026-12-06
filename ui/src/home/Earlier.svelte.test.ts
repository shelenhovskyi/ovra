import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import type { HistoryEntry, Request } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import { PAUSE_MS, PastTasks } from "./past.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  localStorage.clear();
  vi.useRealTimers();
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

/** The fake core, answering `agents.history` with the project's sessions that have every word. */
class HistoryCore extends FakeAgentCore {
  override async call(request: Request): Promise<never> {
    if (request.method !== "agents.history") return super.call(request) as Promise<never>;
    const words = request.params.query.toLowerCase().split(/\s+/).filter(Boolean);
    const data: HistoryEntry[] = this.sessions
      .filter((s) => words.every((w) => s.title.toLowerCase().includes(w)))
      .map((session) => ({ session: { ...session }, snippet: null }));
    return { type: "agents.history", data } as never;
  }
}

it("drops the reply of an older search", async () => {
  const core = new HistoryCore();
  core.addSession("p1", "Fix sync", { state: "idle" });
  const past = new PastTasks(core, "p1");
  const first = past.search("nothing");
  await past.search("sync");
  await first;
  expect(past.entries.map((e) => e.session.title)).toEqual(["Fix sync"]);
});

/** Types `words` into the search field and lets the search run. */
async function searchFor(words: string) {
  const search = target.querySelector<HTMLInputElement>('input[type="search"]');
  if (!search) throw new Error("no search");
  search.value = words;
  search.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  vi.advanceTimersByTime(PAUSE_MS);
  await settle();
}

it("offers no search in a project without any task, only a calm empty state", async () => {
  const core = new HistoryCore();
  const workspace = new Workspace();
  workspace.project = { id: "p9", name: "empty", root: "/empty", last_opened_ms: null, trusted: false };
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  await agentSessions(core).load("p9");
  app = mount(TestHost, { target, props: { transport: core, workspace, view: "earlier" } });
  await settle();
  expect(target.querySelector('input[type="search"]')).toBeNull();
  expect(target.querySelector("[data-testid=earlier-empty] h2")?.textContent).toBe("No earlier tasks");
});

it("lists tasks no longer in the list, finds any task, opens one, and archives one at once with Undo", async () => {
  const core = new HistoryCore();
  core.addSession("p1", "Fix sync", { state: "idle" });
  core.addSession("p1", "Add export", { state: "stopped" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const sessions = agentSessions(core);
  await sessions.load("p1");
  app = mount(TestHost, { target, props: { transport: core, workspace, view: "earlier" } });
  await settle();
  const titles = () => [...target.querySelectorAll(".row .title")].map((e) => e.textContent);
  const metas = () => [...target.querySelectorAll(".row .meta")].map((e) => e.textContent?.trim());
  // Both are still in the list: nothing is earlier yet.
  expect(titles()).toEqual([]);
  expect(target.textContent).toContain("No earlier tasks in this project.");

  await sessions.close("s2");
  await settle();
  expect(titles()).toEqual(["Add export"]);
  expect(metas()[0]).not.toContain("Archived");

  // A search finds a task still in the list too, and archives it.
  await searchFor("sync");
  expect(titles()).toEqual(["Fix sync"]);
  const archive = [...target.querySelectorAll<HTMLElement>("li")]
    .find((li) => li.textContent?.includes("Fix sync"))
    ?.querySelector<HTMLElement>(".btn");
  archive?.click();
  await settle();
  expect(sessions.closed.has("s1")).toBe(true);
  expect(document.activeElement?.textContent).toBe('Archived "Fix sync".');
  expect(metas()[0]).toContain("Archived");
  [...target.querySelectorAll<HTMLElement>(".done .btn")].find((b) => b.textContent === "Undo")?.click();
  await settle();
  expect(sessions.closed.has("s1")).toBe(false);

  await searchFor("export");
  expect(titles()).toEqual(["Add export"]);
  target.querySelector<HTMLElement>(".row")?.click();
  flushSync();
  expect(workspace.selected).toBe("s2");
  expect(workspace.place.sheet).toBeNull();
});

it("says what the list says of a Coordinator whose parts still work", async () => {
  const core = new HistoryCore();
  core.addSession("p1", "Write the notes", { state: "idle" });
  core.addSession("p1", "docs", { state: "working" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: "s1",
    workers: [{ session: "s2", name: "docs", branch: "ovra/t1/docs", worktree: "/wt/t1/docs", kept: null }],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const sessions = agentSessions(core);
  await sessions.load("p1");
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  app = mount(TestHost, { target, props: { transport: core, workspace, view: "earlier" } });
  await settle();
  // Still in the list: only a search shows it here.
  expect(target.textContent).not.toContain("Write the notes");
  await searchFor("notes");
  const row = [...target.querySelectorAll("li")].find((li) => li.textContent?.includes("Write the notes"));
  expect(row?.textContent).toContain("Working");
  expect(row?.textContent).not.toContain("Stopped");
});

it("lists the person's conversations from a terminal and continues one here as a task", async () => {
  const core = new HistoryCore();
  core.addSession("p1", "Fix sync", { state: "stopped" });
  core.fromTerminal.set("p1", [
    { id: "c-1", title: "Add a dark theme", active_ms: Date.now() },
    { id: "c-2", title: "Tidy the README", active_ms: Date.now() },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
  const sessions = agentSessions(core);
  await sessions.load("p1");
  app = mount(TestHost, { target, props: { transport: core, workspace, view: "earlier" } });
  await settle();
  const group = () => target.querySelector('ul[aria-labelledby="earlier-from-terminal"]');
  const titles = () => [...(group()?.querySelectorAll(".title") ?? [])].map((e) => e.textContent);
  expect(titles()).toEqual(["Add a dark theme", "Tidy the README"]);

  // The search finds them by name too.
  const search = target.querySelector<HTMLInputElement>('input[type="search"]');
  if (!search) throw new Error("no search");
  search.value = "readme";
  search.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  vi.advanceTimersByTime(PAUSE_MS);
  await settle();
  expect(titles()).toEqual(["Tidy the README"]);

  [...(group()?.querySelectorAll<HTMLElement>(".btn") ?? [])].find((b) => b.textContent === "Continue here")?.click();
  await settle();
  expect(core.calls.at(-1)).toEqual({ method: "agents.take_from_terminal", params: { project: "p1", id: "c-2" } });
  expect(workspace.selected).toBe("s2");
  expect(sessions.byId.get("s2")?.resumable).toBe(true);
  expect(group()).toBeNull();
});
