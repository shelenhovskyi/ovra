import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import { agentSessions } from "../agents/sessions.svelte";
import type { PermissionRequest, Request, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { FakePolicyCore } from "../policy/fake-policy";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

it("a task's chip offers Ask first, Auto and Bypass and runs a waiting request only from the second press", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  const waiting = { id: "r1", session: "s1", project: "p1", tool: "Bash", input: {}, title: null } as PermissionRequest;
  const sandbox = { state: "unavailable", reason: "The macOS sandbox has not been tested yet." };
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox };
  const sent: Request[] = [];
  /** Whether levels counted when each task change landed. */
  const before: boolean[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      sent.push(request);
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
      if (request.method === "permissions.pending")
        return Promise.resolve({ type: "permissions.pending", data: [waiting] });
      if (request.method === "agents.set_access") {
        before.push(core.unsandboxed.has("p1"));
        return Promise.resolve({ type: "ok" });
      }
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
  };
  const session = {
    id: "s1",
    project: "p1",
    title: "Fix the chart",
    mode: "isolated",
    status: { state: "working" },
    sandbox: null,
    sandbox_reported: true,
  } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace, session } });
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);

  // No sandbox is the computer's, said once by the setup line: the chip does not repeat it.
  expect($("task-access")?.textContent).toBe("Access: Ask first");
  expect($("task-access-risk")).toBeNull();
  $("task-access")?.click();
  await settle();
  // Three levels, like Claude's own modes; Edit files and Work alone are not offered.
  const rows = [...target.querySelectorAll<HTMLElement>("[data-testid=access-menu] [role=radio]")];
  expect(rows.map((r) => r.dataset.level)).toEqual(["ask_first", "auto", "bypass"]);
  $("access-level-auto")?.click();
  await settle();
  expect($("access-risk")?.textContent).toContain("Claude's check stops risky steps");
  expect($("access-risk")?.textContent).toContain("The 1 waiting command then runs.");
  expect($("access-confirm")?.textContent).toBe("Use Auto");
  $("access-confirm")?.click();
  await settle();
  expect(sent.filter((r) => r.method === "agents.set_access").map((r) => r.params)).toEqual([
    { session: "s1", level: "auto", run_waiting: ["r1"] },
  ]);
  // Auto needs no yes to levels without a sandbox: the project's switches stay as they were.
  expect(before).toEqual([false]);
  expect(core.unsandboxed.has("p1")).toBe(false);
  unmount(app);
  target.remove();
});

it("a Coordinator job's chip is decided as its parts' copies, and at Auto names the folder rules that still ask", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", [
    { tool: "ReadFolder", match: "/Users/me/Downloads", action: "auto" },
    { tool: "WriteFolder", match: "/Users/me/Downloads", action: "deny" },
  ]);
  core.unsandboxed.add("p1");
  const sandbox = { state: "unavailable", reason: "The macOS sandbox has not been tested yet." };
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox };
  // The coordinator works in the person's folder; its part in a copy.
  const coordinator = {
    id: "s1",
    project: "p1",
    title: "Triage the feedback",
    mode: "direct",
    access: "auto",
    status: { state: "working" },
    sandbox: null,
    sandbox_reported: true,
  } as unknown as SessionInfo;
  const part = { ...coordinator, id: "s2", mode: "isolated" } as SessionInfo;
  const task = { id: "t1", project: "p1", coordinator: "s1", workers: [{ session: "s2", name: "a" }] };
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
      if (request.method === "agents.list") return Promise.resolve({ type: "agents.list", data: [coordinator, part] });
      if (request.method === "orchestration.list") return Promise.resolve({ type: "orchestration.list", data: [task] });
      if (request.method === "permissions.pending") return Promise.resolve({ type: "permissions.pending", data: [] });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
  };
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  void agentSessions(transport).load("p1");
  const app = mount(TestHost, { target, props: { transport, workspace, session: coordinator } });
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);
  $("task-access")?.click();
  await settle();
  // The levels a task in copies has; no line about the person's own folder.
  expect($("access-level-auto")).not.toBeNull();
  expect($("access-menu")?.textContent).not.toContain("not in a copy");
  expect($("access-stay")?.textContent?.trim()).toBe(
    "This folder rule still asks: /Users/me/Downloads. Change it in Settings > Access > Folders.",
  );
  unmount(app);
  target.remove();
});

it("without its chip, the access names its level for a menu item and opens when asked", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox: { state: "ready" } };
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
      if (request.method === "permissions.pending") return Promise.resolve({ type: "permissions.pending", data: [] });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
  };
  const chipless = {
    id: "s1",
    project: "p1",
    title: "Fix the chart",
    mode: "isolated",
    status: { state: "working" },
    sandbox: null,
    sandbox_reported: true,
  } as unknown as SessionInfo;
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace, chipless } });
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);

  expect($("task-access")).toBeNull();
  expect($("open-access")?.textContent).toMatch(/^Access: /);
  expect($("access-level-auto")).toBeNull();
  $("open-access")?.click();
  await settle();
  expect($("access-level-auto")).not.toBeNull();
  unmount(app);

  // A task whose level differs from the project's shows it in its header.
  const other = mount(TestHost, {
    target,
    props: { transport, workspace, chipless: { ...chipless, access: "auto" } as SessionInfo },
  });
  await settle();
  expect($("task-access")?.textContent).toBe("Access: Auto");
  unmount(other);
  target.remove();
});
