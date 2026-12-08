import { flushSync, mount, tick, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  vi.useRealTimers();
  document.body.replaceChildren();
});

it("shows each background command with its time, its output on a press, and stops it", async () => {
  vi.useFakeTimers({ now: 1_000_000 });
  const core = new FakeAgentCore();
  const sessions = agentSessions(core);
  await core.call({
    method: "agents.start",
    params: { project: "p1", agent: "claude", mode: "direct", prompt: "Run" },
  });
  await sessions.load("p1");
  const id = [...sessions.byId.keys()][0] ?? "";
  core.status(id, { state: "idle" });
  core.background(id, [
    { id: "b1", description: "Run both test targets", kind: "command", started_ms: 1_000_000 - 4 * 60_000 },
  ]);
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace: new Workspace(), session: id } });
  flushSync();
  const rows = () => [...document.querySelectorAll("[data-testid=task-background]")];
  expect(rows()).toHaveLength(1);
  expect(rows()[0]?.textContent).toContain("Run both test targets");
  expect(rows()[0]?.textContent).toContain("4m 00s");
  // What it is at, without a press, and what the agent waits for on hover.
  await vi.advanceTimersByTimeAsync(0);
  await tick();
  expect(rows()[0]?.querySelector("[data-testid=task-background-last]")?.textContent).toBe("output of b1");
  expect(rows()[0]?.getAttribute("title")).toBe('Waiting for "Run both test targets" · 4 min');

  rows()[0]?.querySelector<HTMLButtonElement>("button.what")?.click();
  flushSync();
  await vi.advanceTimersByTimeAsync(0);
  await tick();
  expect(document.querySelector("[data-testid=task-background-output]")?.textContent).toBe("output of b1");

  [...(rows()[0]?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.includes("Stop"))?.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(core.sent("agents.stop_background")).toEqual([
    { method: "agents.stop_background", params: { session: id, job: "b1" } },
  ]);
  flushSync();
  expect(rows()).toHaveLength(0);
});
