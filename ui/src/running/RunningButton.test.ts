import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import type { DevServerInfo, Request, ResponseFor, Schedule, TerminalCommand } from "../lib/protocol";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

/** The agents' fake, with servers and terminal commands. */
class RunningCore extends FakeAgentCore {
  servers: DevServerInfo[] = [];
  commands: TerminalCommand[] = [];
  schedules: Schedule[] = [];

  override async call<R extends Request>(request: R): Promise<ResponseFor<R>> {
    switch (request.method) {
      case "terminals.commands":
        this.calls.push(request);
        return { type: "terminals.commands", data: { commands: this.commands } } as ResponseFor<R>;
      case "servers.overview":
        this.calls.push(request);
        return { type: "servers.overview", data: { servers: this.servers } } as ResponseFor<R>;
      case "schedules.enabled":
        return { type: "schedules.enabled", data: { enabled: this.schedules.length > 0 } } as ResponseFor<R>;
      case "schedules.list":
        return { type: "schedules.list", data: this.schedules } as ResponseFor<R>;
      case "browser.close":
      case "servers.stop":
      case "terminals.input":
        this.calls.push(request);
        return { type: "ok" } as ResponseFor<R>;
      default:
        return super.call(request);
    }
  }
}

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  vi.useFakeTimers({ now: new Date("2026-12-03T12:00:00Z") });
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
const button = () => target.querySelector<HTMLButtonElement>("[data-testid=running-button]");
const rows = () => [...target.querySelectorAll<HTMLElement>("[data-testid=running-row]")];

const server = (over: Partial<DevServerInfo> = {}): DevServerInfo => ({
  id: "srv1",
  project: "p1",
  name: "web",
  work_dir: null,
  status: { state: "ready" },
  generation: 1,
  port: 5173,
  started_by: { kind: "person" },
  ...over,
});

it("says nothing while nothing runs", async () => {
  const core = new RunningCore();
  core.addSession("p1", "Done earlier", { state: "stopped" });
  app = mount(TestHost, { props: { transport: core, workspace: new Workspace() }, target });
  void agentSessions(core).show("p1");
  await settle();
  expect(button()).toBeNull();
});

it("counts a working task, a server and a terminal command, and stops each from its row", async () => {
  const core = new RunningCore();
  core.addSession("p1", "Fix login redirect", { state: "working" });
  core.servers = [server(), server({ id: "srv2", name: "old", status: { state: "exited", code: 0 } })];
  core.commands = [{ id: "t1", line: "just e2e", since_ms: Date.now() - 72_000 }];
  core.projects.push({ id: "p2", name: "site", root: "/site", last_opened_ms: null, trusted: true });
  core.servers = [...core.servers, server({ id: "srv3", project: "p2", name: "docs", port: 4321 })];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { props: { transport: core, workspace }, target });
  void agentSessions(core).show("p1");
  await settle();
  expect(words(button())).toBe("4 running");

  button()?.click();
  await settle();
  expect(rows().map((r) => words(r.querySelector(".go")))).toEqual([
    "Fix login redirect Thinking",
    // Another project's row says which.
    "docs site · localhost:4321",
    "web localhost:5173",
    "just e2e 1 min",
  ]);
  rows()[2]?.querySelector<HTMLButtonElement>("button[aria-label='Stop web']")?.click();
  rows()[3]?.querySelector<HTMLButtonElement>("button[aria-label='Stop just e2e']")?.click();
  rows()[0]?.querySelector<HTMLButtonElement>("button[aria-label='Stop Fix login redirect']")?.click();
  await settle();
  expect(core.sent("servers.stop").map((c) => c.params)).toEqual([{ id: "srv1" }]);
  expect(core.sent("terminals.input").map((c) => c.params)).toEqual([{ id: "t1", data: "\x03" }]);
  expect(core.stopped).toEqual(["s1"]);

  // The core tells what ended: the rows go, the count follows.
  core.emit({
    type: "servers.status",
    data: { id: "srv1", project: "p1", status: { state: "exited", code: null }, generation: 1 },
  });
  core.emit({ type: "terminals.command", data: { id: "t1", command: null } });
  await settle();
  expect(words(button())).toBe("2 running");
});

it("follows commands and servers that start later, and opens where a row lives", async () => {
  const core = new RunningCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { props: { transport: core, workspace }, target });
  await settle();
  expect(button()).toBeNull();

  core.emit({ type: "terminals.command", data: { id: "t2", command: { line: "cargo watch", since_ms: Date.now() } } });
  core.servers = [server()];
  core.emit({
    type: "servers.status",
    data: { id: "srv1", project: "p1", status: { state: "starting" }, generation: 1 },
  });
  await settle();
  expect(words(button())).toBe("2 running");

  button()?.click();
  await settle();
  rows()
    .find((r) => words(r)?.includes("cargo watch"))
    ?.querySelector<HTMLButtonElement>(".go")
    ?.click();
  await settle();
  expect(workspace.side).toMatchObject({ open: true, tab: "terminal", scope: "project" });
  expect(target.querySelector("[data-testid=running-list]")).toBeNull();

  button()?.click();
  await settle();
  rows()
    .find((r) => words(r)?.includes("web"))
    ?.querySelector<HTMLButtonElement>(".go")
    ?.click();
  expect(workspace.place.sheet).toEqual({ kind: "view", name: "servers" });
});

it("opens a task of another project in its own project, and stops it with a stop button", async () => {
  const core = new RunningCore();
  core.projects.push({ id: "p2", name: "site", root: "/site", last_opened_ms: null, trusted: true });
  core.addSession("p2", "Rename the pages", { state: "working" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { props: { transport: core, workspace }, target });
  void agentSessions(core).show("p2");
  await settle();

  button()?.click();
  await settle();
  const stop = rows()[0]?.querySelector<HTMLButtonElement>("button[aria-label='Stop Rename the pages']");
  // A stop square, not one more word.
  expect(stop?.textContent?.trim()).toBe("");
  expect(stop?.title).toBe("Stop");

  rows()[0]?.querySelector<HTMLButtonElement>(".go")?.click();
  await settle();
  expect(workspace.project?.id).toBe("p2");
  expect(workspace.selected).toBe("s1");
  expect(target.querySelector("[data-testid=running-list]")).toBeNull();
});

it("shows an agent's browser with Stop that closes its pages, and the next scheduled run", async () => {
  const core = new RunningCore();
  core.addSession("p1", "Check the page", { state: "idle" });
  core.schedules = [
    {
      id: "sch1",
      project: "p1",
      name: "Morning summary",
      prompt: "x",
      kind: "research",
      agent: "claude",
      when: { days: [1, 2, 3, 4, 5], time: "08:00", time_zone: "UTC" },
      paused: false,
      next_ms: Date.parse("2026-12-03T18:40:00"),
      last: null,
      last_session: null,
    },
  ];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { props: { transport: core, workspace }, target });
  void agentSessions(core).show("p1");
  await settle();
  // A next run alone is not something that runs.
  expect(button()).toBeNull();

  const page = { id: "pg1", session: "s1", url: "http://localhost:5173/login", title: "Login" };
  core.emit({ type: "browser.pages", data: { session: "s1", pages: [page] } });
  await settle();
  button()?.click();
  await settle();
  expect(rows().map((r) => words(r.querySelector(".go")))).toEqual(["Check the page localhost:5173"]);
  expect(words(target.querySelector("[data-testid=running-next]"))).toBe("Morning summary · 18:40");

  rows()[0]?.querySelector<HTMLButtonElement>("button[aria-label='Close the browser of Check the page']")?.click();
  await settle();
  expect(core.sent("browser.close").map((c) => c.params)).toEqual([{ page: "pg1" }]);
  expect(rows()).toHaveLength(0);
  // The list stays open where the person is, and says so.
  expect(words(target.querySelector("[data-testid=running-list]"))).toContain("Nothing runs now.");
});

it("stops every task and command at once, and Undo lets the tasks go on", async () => {
  const core = new RunningCore();
  core.addSession("p1", "Fix login redirect", { state: "working" });
  core.addSession("p1", "Write the notes", { state: "working" });
  core.servers = [server()];
  core.commands = [{ id: "t1", line: "just e2e", since_ms: Date.now() }];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { props: { transport: core, workspace }, target });
  void agentSessions(core).show("p1");
  await settle();
  button()?.click();
  await settle();

  // Stop all and each row's Stop look the same: the stop square on a plain
  // button; a row's says Stop in its tooltip and names what in its label.
  const all = target.querySelector<HTMLButtonElement>("[data-testid=running-stop-all]");
  const row = rows()[0]?.querySelector<HTMLButtonElement>("button[aria-label='Stop Fix login redirect']");
  for (const b of [all, row]) {
    expect(b?.className).toMatch(/\bbtn sm stop\b/);
    expect(b?.querySelector("svg.icon")).not.toBeNull();
  }
  expect(words(all)).toBe("Stop all");
  expect(row?.title).toBe("Stop");
  expect(row?.classList.contains("quiet")).toBe(false);

  all?.click();
  await settle();
  // Tasks and commands stop; a server is no task's work and stays.
  expect(core.stopped).toEqual(["s1", "s2"]);
  expect(core.sent("terminals.input").map((c) => c.params)).toEqual([{ id: "t1", data: "\x03" }]);
  expect(core.sent("servers.stop")).toEqual([]);
  expect(words(target.querySelector(".all"))).toBe("Stopped 2 tasks. Undo");

  target.querySelector<HTMLButtonElement>("[data-testid=running-undo]")?.click();
  await settle();
  expect(core.sent("agents.go_on").map((c) => c.params)).toEqual([{ sessions: ["s1", "s2"] }]);
  expect(target.querySelector("[data-testid=running-undo]")).toBeNull();
});
