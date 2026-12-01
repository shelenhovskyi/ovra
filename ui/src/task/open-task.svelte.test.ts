import { expect, it, vi } from "vitest";
import { asides } from "../agents/asides.svelte";
import { contextDrafts } from "../agents/context.svelte";
import { FakeAgentCore } from "../agents/fake-core";
import { providers } from "../agents/providers.svelte";
import { agentSessions } from "../agents/sessions.svelte";
import { browserPicks } from "../browser/picks.svelte";
import type { AgentStatus } from "../lib/protocol";
import { MAX_QUEUED } from "../lib/protocol/agents";
import { OpenTask } from "./open-task.svelte";

const settle = () => new Promise((resolve) => setImmediate(resolve));

/** The model of the project's first session, as the panel makes it, once the session list is in. */
async function openTask(core: FakeAgentCore) {
  const sessions = agentSessions(core);
  const focusReply = vi.fn(async () => undefined);
  const task = new OpenTask({
    sessions,
    picks: browserPicks(core),
    asides: asides(core),
    drafts: contextDrafts(core),
    names: providers(core),
    session: () => sessions.byId.get("s1") ?? null,
    focusReply,
  });
  await sessions.show("p1");
  await settle();
  return { task, focusReply, asides: asides(core) };
}

function session(status: AgentStatus): FakeAgentCore {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix it", status);
  return core;
}

it("queues a reply while the agent works, takes it back to edit, and sends at once when idle", async () => {
  const core = session({ state: "working" });
  const { task, focusReply } = await openTask(core);
  // An empty box: the button is there but off.
  expect(task.sendLabel).toBe("Send after this step");
  expect(task.canSend).toBe(false);
  task.reply = "also the tests";
  expect(task.canSend).toBe(true);
  expect(task.sendTitle).toBe("Waits until Claude finishes this step, then sends");
  await task.send();
  await settle();
  expect(core.sent("agents.queue").map((c) => c.params)).toEqual([{ session: "s1", text: "also the tests" }]);
  expect(task.reply).toBe("");
  const queued = task.current?.queue ?? [];
  expect(queued.map((m) => m.text)).toEqual(["also the tests"]);

  // Edit takes it back into the box, after what the person had typed.
  task.reply = "first ";
  await task.editQueued(queued[0] ?? { id: 0, text: "" });
  expect(core.sent("agents.unqueue").map((c) => c.params)).toEqual([{ session: "s1", id: 1 }]);
  expect(task.reply).toBe("first\n\nalso the tests");
  expect(focusReply).toHaveBeenCalledOnce();

  task.reply = "again";
  await task.send();
  await settle();
  await task.removeQueued(task.current?.queue?.[0] ?? { id: 0, text: "" });
  await settle();
  expect(task.current?.queue).toEqual([]);

  // Idle again: the reply goes at once.
  core.status("s1", { state: "idle" });
  expect(task.sendLabel).toBe("Send");
  expect(task.sendTitle).toBeUndefined();
  task.reply = "thanks";
  await task.send();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual(["thanks"]);
  expect(task.reply).toBe("");
});

it("says when the queue is full, and the reply waits in the box", async () => {
  const core = session({ state: "working" });
  const [info] = core.sessions;
  if (info) info.queue = Array.from({ length: MAX_QUEUED }, (_, i) => ({ id: i + 1, text: `m${i}` }));
  const { task } = await openTask(core);
  task.reply = "one more";
  expect(task.queueFull).toBe(true);
  expect(task.queueLine).toBe(`${MAX_QUEUED} messages wait already`);
  expect(task.canSend).toBe(false);
});

it("asks a /btw question beside the running turn, one at a time", async () => {
  const core = session({ state: "working" });
  let answer: (text: string) => void = () => undefined;
  core.asideAnswer = () => new Promise((resolve) => (answer = resolve));
  const { task, asides } = await openTask(core);

  task.reply = "/btw which file now?";
  expect(task.sideQuestion).toBe(true);
  expect(task.sendLabel).toBe("Ask now");
  expect(task.sendTitle).toBe("Claude answers without stopping");
  expect(task.canSend).toBe(true);
  await task.send();
  expect(core.sent("agents.aside").map((c) => c.params)).toEqual([{ session: "s1", question: "which file now?" }]);
  expect(core.sent("agents.queue")).toEqual([]);
  expect(task.reply).toBe("");
  // One at a time: the next question stays in the box.
  task.reply = "/btw and then?";
  expect(task.canSend).toBe(false);
  await task.send();
  expect(core.sent("agents.aside")).toHaveLength(1);
  expect(task.reply).toBe("/btw and then?");

  answer("**src/a.ts**");
  await settle();
  expect(asides.of("s1").map((a) => a.answer)).toEqual(["**src/a.ts**"]);
  expect(task.canSend).toBe(true);
});

it("keeps why a side question failed, and sends /btw as text once the agent is idle", async () => {
  const core = session({ state: "waiting_for_approval" });
  core.asideAnswer = () => Promise.reject(new Error("the task is not running"));
  const { task, asides } = await openTask(core);
  task.reply = "/btw why?";
  await task.send();
  await settle();
  expect(asides.of("s1").map((a) => a.error)).toEqual(["the task is not running"]);

  core.status("s1", { state: "idle" });
  task.reply = "/btw why?";
  expect(task.sideQuestion).toBe(false);
  expect(task.sendLabel).toBe("Send");
  await task.send();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual(["/btw why?"]);
});

it("offers no /btw for an agent that cannot branch its conversation", async () => {
  const core = session({ state: "working" });
  const [claude] = core.providers;
  if (claude) claude.capabilities.fork = false;
  const { task } = await openTask(core);
  task.reply = "/btw why?";
  expect(task.canAside).toBe(false);
  expect(task.sendLabel).toBe("Send after this step");
});

it("runs one action at a time and keeps why the last one failed", async () => {
  const core = session({ state: "idle" });
  const [info] = core.sessions;
  if (info) info.planning = true;
  const { task } = await openTask(core);
  let finish: () => void = () => undefined;
  const first = task.run(() => new Promise<void>((resolve) => (finish = resolve)));
  expect(task.busy).toBe(true);
  const second = vi.fn(async () => undefined);
  await task.run(second);
  expect(second).not.toHaveBeenCalled();
  finish();
  await first;
  await task.run(() => Promise.reject(new Error("no luck")));
  expect(task.error).toBe("no luck");
  expect(task.busy).toBe(false);

  await task.approvePlan();
  expect(core.sent("agents.approve_plan").map((c) => c.params)).toEqual([{ session: "s1" }]);
  expect(task.error).toBeNull();
});
