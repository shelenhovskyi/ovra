import { flushSync } from "svelte";
import { beforeEach, expect, it } from "vitest";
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
