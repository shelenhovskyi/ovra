import { flushSync } from "svelte";
import { afterEach, beforeEach, expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { needsWalk } from "./walk.svelte";

beforeEach(() => {
  // Sessions other tests closed in this shared module stay closed in storage.
  localStorage.clear();
});

afterEach(() => {
  document.body.replaceChildren();
});

it("goes to each waiting thing once, opens its task on the part that asks and focuses it, then ends", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "waiting_for_approval" });
  core.addSession("p1", "Upgrade sqlx", { state: "waiting_for_approval" });
  const walk = needsWalk(core);
  await agentSessions(core).show("p1");
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  core.ask({ id: "q2", session: "s2", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  flushSync();
  // What the sheet would show: the box of the first request, and the second task's card.
  document.body.innerHTML = `<div data-need="tool:q1" tabindex="-1"></div><div data-need-lead="s2" tabindex="-1"></div>`;
  const workspace = new Workspace();
  expect(walk.left).toBe(2);

  expect(await walk.go(workspace)).toBe(true);
  expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "conversation" });
  expect(document.activeElement?.getAttribute("data-need")).toBe("tool:q1");
  expect(walk.left).toBe(1);

  expect(await walk.go(workspace)).toBe(true);
  expect(workspace.place.sheet).toMatchObject({ session: "s2" });
  expect(document.activeElement?.getAttribute("data-need-lead")).toBe("s2");
  expect(walk.left).toBe(0);
  expect(await walk.go(workspace)).toBe(false);

  // A new one is visited too, once.
  core.ask({ id: "q3", session: "s1", project: "p1", tool: "Bash", input: { command: "pwd" }, title: null });
  flushSync();
  expect(walk.left).toBe(1);
  expect(await walk.go(workspace)).toBe(true);
  expect(await walk.go(workspace)).toBe(false);
});
