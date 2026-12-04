import { beforeEach, expect, it } from "vitest";
import { review } from "../inbox/fake-review";
import type { Task } from "../lib/protocol";
import { AutoArchive } from "./archive.svelte";
import { FakeAgentCore } from "./fake-core";
import { AgentSessions } from "./sessions.svelte";

beforeEach(() => localStorage.clear());

function solo(core: FakeAgentCore, title: string): string {
  const info = core.addSession("p1", title, { state: "idle" });
  info.mode = "isolated";
  const id = `t${core.tasks.length + 1}`;
  core.tasks.push({
    id,
    project: "p1",
    coordinator: null,
    workers: [{ session: info.id, name: "agent", branch: `ovra/${id}/agent`, worktree: `/wt/${id}`, kept: null }],
    limits: { max_workers: 1, budget_micro_usd: null },
    spent_micro_usd: 0,
  } satisfies Task);
  return info.id;
}

/** The core would not remove that worker's copy. */
function keep(core: FakeAgentCore, task: number, worker: number): void {
  const w = core.tasks[task]?.workers[worker];
  if (w) w.kept = "it holds .env, which git ignores";
}

async function setUp(core: FakeAgentCore) {
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  return { sessions, archive: new AutoArchive(sessions) };
}

/** Lets the archive's close (a stop, then the hide) finish. */
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

it("archives kept and discarded tasks once the person is not looking at them", async () => {
  const core = new FakeAgentCore();
  const kept = solo(core, "Kept");
  const discarded = core.addSession("p1", "Discarded here", { state: "idle" }).id;
  const open = solo(core, "Still open");
  const looked = solo(core, "Kept, on screen");
  core.reviews = [
    review("r1", { session: kept, mode: "isolated", state: "approved", can_undo_keep: true }),
    review("r2", { session: discarded, state: "rejected" }),
    review("r3", { session: open, mode: "isolated" }),
    review("r4", { session: looked, mode: "isolated", state: "approved" }),
  ];
  const { sessions, archive } = await setUp(core);
  archive.sweep("p1", looked);
  await settle();
  expect([...sessions.closed].sort()).toEqual([kept, discarded].sort());
  // Archiving stops them, so the core removes their copies once nothing waits.
  expect(core.stopped).toEqual([kept, discarded]);
  // The one on screen goes once the person leaves it.
  archive.sweep("p1", null);
  await settle();
  expect(sessions.closed.has(looked)).toBe(true);
  expect(sessions.closed.has(open)).toBe(false);
});

it("leaves a task that works, waits or was never decided", async () => {
  const core = new FakeAgentCore();
  const working = solo(core, "Working again");
  core.status(working, { state: "working" });
  const partly = solo(core, "Partly kept");
  const nothing = solo(core, "No review");
  core.reviews = [
    review("r1", { session: working, mode: "isolated", state: "approved" }),
    review("r2", { session: partly, mode: "isolated", state: "partly_approved" }),
  ];
  const { sessions, archive } = await setUp(core);
  archive.sweep("p1", null);
  await settle();
  expect([...sessions.closed]).toEqual([]);
  expect(core.stopped).toEqual([]);
  expect(sessions.byId.has(nothing)).toBe(true);
});

it("archives a split task only once every part was kept or discarded", async () => {
  const core = new FakeAgentCore();
  const boss = core.addSession("p1", "Split", { state: "idle" });
  const one = core.addSession("p1", "one", { state: "stopped" });
  const two = core.addSession("p1", "two", { state: "stopped" });
  for (const w of [one, two]) w.mode = "isolated";
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: boss.id,
    workers: [one, two].map((w) => ({
      session: w.id,
      name: w.title,
      branch: `ovra/t1/${w.title}`,
      worktree: `/wt/t1/${w.title}`,
      kept: null,
    })),
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.reviews = [
    review("r1", { session: one.id, mode: "isolated", state: "approved" }),
    review("r2", { session: two.id, mode: "isolated" }),
  ];
  const { sessions, archive } = await setUp(core);
  archive.sweep("p1", null);
  await settle();
  expect(sessions.closed.size).toBe(0);
  // Not while one of its parts is on screen.
  core.reviews[1] = review("r2", { session: two.id, mode: "isolated", state: "rejected" });
  await sessions.loadReviews("p1");
  archive.sweep("p1", two.id);
  await settle();
  expect(sessions.closed.size).toBe(0);
  archive.sweep("p1", null);
  await settle();
  expect([...sessions.closed].sort()).toEqual([boss.id, one.id, two.id].sort());
  // Git would not remove one part's copy: the task comes back with its parts.
  keep(core, 0, 1);
  await sessions.load("p1");
  archive.sweep("p1", null);
  expect(sessions.closed.size).toBe(0);
});

it("brings a task back when its keep is undone or its copy had to stay, but not one the person archived", async () => {
  const core = new FakeAgentCore();
  const undone = solo(core, "Undone later");
  const stays = solo(core, "Copy stays");
  const mine = solo(core, "Archived by the person");
  core.reviews = [
    review("r1", { session: undone, mode: "isolated", state: "approved" }),
    review("r2", { session: stays, mode: "isolated", state: "approved" }),
    review("r3", { session: mine, mode: "isolated" }),
  ];
  const { sessions, archive } = await setUp(core);
  await sessions.close(mine);
  archive.sweep("p1", null);
  await settle();
  expect(sessions.closed.size).toBe(3);
  // What it archived itself is remembered across a restart.
  expect(JSON.parse(localStorage.getItem("ovra.agents.auto_archived.p1") ?? "[]")).toEqual([undone, stays]);

  // Undo keep: the same changes wait again. And git would not remove the other copy.
  core.reviews[0] = review("r1", { session: undone, mode: "isolated" });
  keep(core, 1, 0);
  await sessions.load("p1");
  archive.sweep("p1", null);
  expect(sessions.closed.has(undone)).toBe(false);
  expect(sessions.closed.has(stays)).toBe(false);
  expect(sessions.closed.has(mine)).toBe(true);
  expect(localStorage.getItem("ovra.agents.auto_archived.p1")).toBe("[]");
});

it("waits until the tasks are read before it archives a copy's session", async () => {
  const core = new FakeAgentCore();
  const worker = core.addSession("p1", "A task's part", { state: "stopped" });
  worker.mode = "isolated";
  core.reviews = [review("r1", { session: worker.id, mode: "isolated", state: "approved" })];
  // No task lists it yet: it could be one of a task's parts.
  const { sessions, archive } = await setUp(core);
  archive.sweep("p1", null);
  await settle();
  expect(sessions.closed.size).toBe(0);
});

it("ends a task that stopped on its own when it is archived, so its copy can go", async () => {
  const core = new FakeAgentCore();
  const kept = solo(core, "Stopped with Ovra");
  core.status(kept, { state: "stopped" });
  core.reviews = [review("r1", { session: kept, mode: "isolated", state: "approved" })];
  const { sessions, archive } = await setUp(core);
  archive.sweep("p1", null);
  await settle();
  expect(sessions.closed.has(kept)).toBe(true);
  // Only the person's stop ends a task: archiving says it for a stopped one too.
  expect(core.stopped).toEqual([]);
  expect(core.calls.filter((c) => c.method === "orchestration.stop").map((c) => c.params)).toEqual([{ task: "t1" }]);
});
