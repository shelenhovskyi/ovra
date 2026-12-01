import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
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

it("a task's chip shows its level and risk, runs a waiting request only from the second press, and says yes to levels after the task's own change", async () => {
  const core = new FakePolicyCore();
  core.rules.set("p1", []);
  const waiting = { id: "r1", session: "s1", project: "p1", tool: "Bash", input: {}, title: null } as PermissionRequest;
  const sandbox = { state: "unavailable", reason: "The macOS sandbox has not been tested yet." };
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox };
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      if (request.method.startsWith("policy.")) return core.call(request);
      sent.push(request);
      if (request.method === "setup.check") return Promise.resolve({ type: "setup.report", data: report });
      if (request.method === "permissions.pending")
        return Promise.resolve({ type: "permissions.pending", data: [waiting] });
      if (request.method === "agents.set_access") {
        // The task's change lands before the project's yes.
        expect(core.unsandboxed.has("p1")).toBe(false);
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

  expect($("task-access")?.textContent).toBe("Ask first· No sandbox");
  $("task-access")?.click();
  await settle();
  $("access-level-edit_files")?.click();
  await settle();
  // Without a sandbox the yes to levels reaches the whole project, and the box says so.
  expect($("access-risk")?.textContent).toContain("Levels then count for every task in spark on this Mac");
  expect($("access-confirm")?.textContent).toBe("Use Edit files and run the 1 waiting command");
  $("access-confirm")?.click();
  await settle();
  expect(sent.filter((r) => r.method === "agents.set_access").map((r) => r.params)).toEqual([
    { session: "s1", level: "edit_files", run_waiting: ["r1"] },
  ]);
  expect(core.unsandboxed.has("p1")).toBe(true);
  expect(core.savedAnswers.get("p1")).toBe(false);
  unmount(app);
  target.remove();
});
