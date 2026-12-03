import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import type { ServerInfo } from "../lib/protocol/servers";
import { Workspace } from "../shell/workspace.svelte";
import { takeWish } from "./preview-wish.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

const server = (id: string, session: string, state: "ready" | "starting" = "ready"): ServerInfo => ({
  id,
  project: "p1",
  name: id === "srv1" ? "web" : "api",
  work_dir: session,
  status: { state },
  generation: 1,
  port: id === "srv1" ? 5173 : 8080,
  started_by: { kind: "agent", session },
});

it("offers the task's running server quietly and opens it in Preview on a press", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  const sessions = agentSessions(core);
  await core.call({
    method: "orchestration.start",
    params: { project: "p1", prompt: "Landing page", solo: true },
  });
  await sessions.load("p1");
  const session = [...sessions.byId.keys()][0] ?? "";
  const props = $state({
    transport: core,
    workspace,
    session,
    servers: [server("srv1", session, "starting")],
  });
  app = mount(TestHost, { target: document.body, props });
  flushSync();
  const line = () => document.querySelector("[data-testid=preview-line]");
  expect(line()).toBeNull();

  props.servers = [server("srv1", session), server("srv2", "other")];
  flushSync();
  expect(line()?.textContent).toContain("web is running");
  props.servers = [server("srv1", session), { ...server("srv2", session) }];
  flushSync();
  expect(line()?.textContent).toContain("2 servers are running");

  line()?.querySelector("button")?.click();
  flushSync();
  expect(workspace.side).toMatchObject({
    open: true,
    tab: "preview",
    scope: "task",
  });
  expect(takeWish(session)).toBe("srv1");
  // Preview shows: the line has nothing more to say.
  expect(line()).toBeNull();
});
