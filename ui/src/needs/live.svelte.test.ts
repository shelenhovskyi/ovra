import { flushSync } from "svelte";
import { beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { liveNeeds } from "./live.svelte";
import { needsWalk } from "./walk.svelte";

beforeEach(() => {
  localStorage.clear();
});

it("keeps counting after the component that asked for the list first is gone", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the typo", { state: "waiting_for_approval" });
  await agentSessions(core).show("p1");
  // A task's centre asks first and reads the count, then a project switch unmounts it.
  const gone = $effect.root(() => {
    $effect(() => {
      void liveNeeds(core).list.length;
      void needsWalk(core).left;
    });
  });
  flushSync();
  gone();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  flushSync();
  expect([liveNeeds(core).list.length, needsWalk(core).left]).toEqual([1, 1]);
});

it("counts a question a solo task's one agent asks the person", async () => {
  const core = new FakeAgentCore();
  const solo = core.addSession("p1", "Fix the upload", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: null,
    workers: [{ session: solo.id, name: "agent", branch: "ovra/agent", worktree: "/w/agent", kept: null }],
    limits: { max_workers: 1, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "worker", name: "agent" },
      body: { kind: "question", to: { kind: "person" }, text: "Which server?" },
      at_ms: 1,
    },
  ]);
  await agentSessions(core).show("p1");
  const stop = $effect.root(() => {
    $effect(() => {
      void liveNeeds(core).list.length;
    });
  });
  await vi.waitFor(() => {
    flushSync();
    expect(liveNeeds(core).list.map((n) => [n.what, n.lead])).toEqual([["question", solo.id]]);
  });
  stop();
});
