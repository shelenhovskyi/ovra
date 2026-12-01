import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import { agentSessions } from "../agents/sessions.svelte";
import type { Request, SessionInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

it("keeps the tasks with full access in sight and turns one off to the level it names", async () => {
  const task = (id: string, access: SessionInfo["access"], state = "working") =>
    ({ id, project: "p1", title: `Task ${id}`, mode: "isolated", status: { state }, access }) as unknown as SessionInfo;
  const list = [task("a", "full_access"), task("b", "work_alone"), task("c", "full_access", "stopped")];
  const sent: Request[] = [];
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> => {
      sent.push(request);
      if (request.method === "agents.list") return Promise.resolve({ type: "agents.list", data: list });
      if (request.method === "agents.set_access") return Promise.resolve({ type: "ok" });
      return new Promise(() => {});
    }) as unknown as Transport["call"],
    onEvent: () => () => {},
  };
  // The list lands first; the reads after it (tasks, reviews) never answer here.
  const sessions = agentSessions(transport);
  void sessions.load("p1");
  await expect.poll(() => sessions.inProject("p1").length, { interval: 1 }).toBe(3);
  const project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const target = document.createElement("div");
  document.body.append(target);
  const app = mount(TestHost, { target, props: { transport, workspace: new Workspace(), project } });
  flushSync();
  const $ = (id: string) => target.querySelector<HTMLButtonElement>(`[data-testid=${id}]`);

  // A stopped task no longer has anything to turn off.
  expect($("full-access-tasks")?.textContent).toBe("1 task with full access");
  $("full-access-tasks")?.click();
  flushSync();
  const rows = [...target.querySelectorAll("[data-testid=full-access-task]")];
  expect(rows.map((r) => r.querySelector(".title")?.textContent)).toEqual(["Task a"]);
  rows[0]?.querySelector("button")?.click();
  await Promise.resolve();
  expect(sent.at(-1)).toEqual({ method: "agents.set_access", params: { session: "a", level: "edit_files" } });
  await Promise.resolve();
  $("full-access-stop")?.click();
  await Promise.resolve();
  expect(sent.filter((r) => r.method === "agents.stop").map((r) => r.params)).toEqual([{ session: "a" }]);
  unmount(app);
  target.remove();
});
