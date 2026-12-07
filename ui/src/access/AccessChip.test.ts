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

it("a task's chip shows its level and risk, runs a waiting request only from the second press, and says yes to levels and to commands after the task's own change", async () => {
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

  // No sandbox is the computer's, said once by the setup line: the chip does not repeat it. Only Full access is warm.
  expect($("task-access")?.textContent).toBe("Access: Ask first");
  expect($("task-access-risk")).toBeNull();
  expect($("task-access")?.classList.contains("full")).toBe(false);
  $("task-access")?.click();
  await settle();
  $("access-level-edit_files")?.click();
  await settle();
  // Without a sandbox the yes to levels reaches the whole project, and the box says so.
  expect($("access-risk")?.textContent).toContain("For every task in spark on this Mac.");
  expect($("access-confirm")?.textContent).toBe("Use Edit files");
  $("access-confirm")?.click();
  await settle();
  expect(sent.filter((r) => r.method === "agents.set_access").map((r) => r.params)).toEqual([
    { session: "s1", level: "edit_files", run_waiting: ["r1"] },
  ]);
  // The task's change lands before the project's yes.
  expect(before).toEqual([false]);
  expect(core.unsandboxed.has("p1")).toBe(true);
  expect([core.savedAnswers.get("p1"), core.unsandboxedCommands.has("p1")]).toEqual([false, false]);

  // Work alone: Cancel turns nothing on; the press under its risk sentence lets the project's commands run.
  $("task-access")?.click();
  await settle();
  $("access-level-work_alone")?.click();
  await settle();
  expect($("access-risk")?.textContent).toContain("every Work alone task in spark on this Mac, running ones too");
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=access-risk] button")]
    .find((b) => b.textContent === "Cancel")
    ?.click();
  await settle();
  expect(sent.filter((r) => r.method === "agents.set_access")).toHaveLength(1);
  expect(core.unsandboxedCommands.has("p1")).toBe(false);
  $("access-level-work_alone")?.click();
  await settle();
  $("access-confirm")?.click();
  await settle();
  expect(sent.filter((r) => r.method === "agents.set_access").at(-1)?.params).toMatchObject({ level: "work_alone" });
  expect([core.unsandboxed.has("p1"), core.unsandboxedCommands.has("p1")]).toEqual([true, true]);
  unmount(app);
  target.remove();
});

it("a Coordinator job's chip is decided as its parts' copies, and at Full access names the folder rules that still ask", async () => {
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
    access: "full_access",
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
  // Every level, as a task in copies has; no line about the person's own folder.
  expect($("access-level-edit_files")).not.toBeNull();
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
  expect($("access-level-edit_files")).toBeNull();
  $("open-access")?.click();
  await settle();
  expect($("access-level-edit_files")).not.toBeNull();
  unmount(app);

  // A task whose level differs from the project's shows it in its header.
  const other = mount(TestHost, {
    target,
    props: { transport, workspace, chipless: { ...chipless, access: "full_access" } as SessionInfo },
  });
  await settle();
  expect($("task-access")?.textContent).toBe("Access: Full access");
  unmount(other);
  target.remove();
});
