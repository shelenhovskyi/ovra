import { expect, it } from "vitest";
import { review } from "../inbox/fake-review";
import type { SessionInfo } from "../lib/protocol";
import { FakeAgentCore } from "./fake-core";
import { AgentSessions } from "./sessions.svelte";

it("reads review items once more however many review.changed arrive while a reading runs", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "working" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  const lists = () => core.calls.filter((c) => c.method === "review.list").length;
  const before = lists();
  core.reviews = [review("r1", { session: "s1" })];
  for (let i = 0; i < 5; i++) core.emit({ type: "review.changed", data: { project: "p1", id: "r1" } });
  await sessions.loadReviews("p1");
  // One reading for the first event, one more for the four that came during it.
  expect(lists() - before).toBe(2);
  expect(sessions.reviews.get("s1")?.id).toBe("r1");
});

it("lets panels that open together share one load, while a later load reads again", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "idle" });
  const sessions = new AgentSessions(core);
  const lists = () => core.calls.filter((c) => c.method === "agents.list").length;
  await Promise.all([sessions.show("p1"), sessions.show("p1")]);
  expect(lists()).toBe(1);
  await sessions.show("p1");
  expect(lists()).toBe(2);
  expect(sessions.inProject("p1").map((s) => s.title)).toEqual(["Fix sync"]);
});

it("adds a message once when the transcript's reply overtook its event", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Browse the page", { state: "working" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  const said = { kind: "assistant_text", text: "I will look at the page." } as const;
  // The core added the message, and its reply to agents.transcript went out before the event.
  core.transcripts.set("s1", [said]);
  await sessions.loadTranscript("s1");
  core.emit({ type: "agents.message", data: { session: "s1", message: said, seq: 1 } });
  expect(sessions.transcripts.get("s1")).toEqual([said]);
  // A message after it still comes in.
  core.emit({
    type: "agents.message",
    data: { session: "s1", message: { kind: "assistant_text", text: "Done." }, seq: 2 },
  });
  expect(sessions.transcripts.get("s1")?.map((m) => (m.kind === "assistant_text" ? m.text : m.kind))).toEqual([
    "I will look at the page.",
    "Done.",
  ]);
});

it("keeps since when a session is in its state and what it does now, as the core says them", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "starting" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  const edit = { name: "Edit", call: { kind: "edit" as const, paths: ["src/a.ts"] } };
  core.emit({
    type: "agents.status",
    data: { session: "s1", project: "p1", status: { state: "working" }, since_ms: 5, activity: edit },
  });
  expect([sessions.byId.get("s1")?.status_since_ms, sessions.byId.get("s1")?.activity]).toEqual([5, edit]);
  core.emit({ type: "agents.activity", data: { session: "s1", activity: null } });
  expect(sessions.byId.get("s1")?.activity).toBeUndefined();
  // A status without activity: the session does nothing now.
  core.emit({ type: "agents.activity", data: { session: "s1", activity: edit } });
  core.emit({ type: "agents.status", data: { session: "s1", project: "p1", status: { state: "idle" }, since_ms: 9 } });
  expect([sessions.byId.get("s1")?.status_since_ms, sessions.byId.get("s1")?.activity]).toEqual([9, undefined]);
});

it("keeps a task's access level as each state brings it, absent as the project's", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "idle" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  core.emit({
    type: "agents.status",
    data: { session: "s1", project: "p1", status: { state: "working" }, access: "work_alone" },
  });
  expect(sessions.byId.get("s1")?.access).toBe("work_alone");
  core.emit({ type: "agents.status", data: { session: "s1", project: "p1", status: { state: "idle" } } });
  expect(sessions.byId.get("s1")?.access).toBeUndefined();
});

it("renames a task and shows the core's name for it", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "idle" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  await sessions.rename("s1", "  Fix the login page\nand more");
  expect(sessions.inProject("p1").map((s) => s.title)).toEqual(["Fix the login page"]);
  await expect(sessions.rename("s1", "   ")).rejects.toThrow();
});

it("says a session's changes wait for review only once its agent stopped working on them", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "working" });
  core.reviews = [review("r1", { session: "s1" })];
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  await sessions.loadReviews("p1");
  expect(sessions.waitsForReview("s1")).toBe(false);
  core.status("s1", { state: "idle" });
  expect(sessions.waitsForReview("s1")).toBe(true);
});

it("names a task's part by its title once it has one, with its task, and by its id before", () => {
  const sessions = new AgentSessions(new FakeAgentCore());
  const info = (id: string, title: string, named: boolean) =>
    ({ id, project: "p1", title, named, status: { state: "idle" } }) as unknown as SessionInfo;
  sessions.byId.set("t1", info("t1", "Ship the paywall", true));
  sessions.byId.set("w1", info("w1", "Compare the paywall screens with the", false));
  sessions.roles.set("w1", { kind: "worker", name: "figma-check", coordinator: "t1" } as never);
  expect(sessions.name("w1")).toBe("figma-check · Ship the paywall");
  sessions.byId.set("w1", info("w1", "Check the paywall against Figma", true));
  expect(sessions.name("w1")).toBe("Check the paywall against Figma · Ship the paywall");
  expect(sessions.partTitle("w1")).toBe("Check the paywall against Figma");
  expect(sessions.partTitle("t1")).toBeUndefined();
});

it("keeps a task at work while a task an agent started for it in another project works", () => {
  const sessions = new AgentSessions(new FakeAgentCore());
  const info = (id: string, project: string, state: string) =>
    ({ id, project, title: id, named: true, status: { state } }) as unknown as SessionInfo;
  sessions.byId.set("lead", info("lead", "ios", "idle"));
  sessions.roles.set("lead", { kind: "coordinator", task: "t1" });
  sessions.byId.set("check", info("check", "backend", "working"));
  sessions.roles.set("check", {
    kind: "worker",
    task: "t9",
    coordinator: null,
    serves: { project: "ios", task: "t1" },
  } as never);
  expect(sessions.taskWorks("lead")).toBe(true);
  // Its answer is back: the lead's task stands on its own again.
  sessions.byId.set("check", info("check", "backend", "idle"));
  expect(sessions.taskWorks("lead")).toBe(false);
  // The same task id in another project is another task.
  sessions.byId.set("check", info("check", "backend", "working"));
  sessions.roles.set("check", {
    kind: "worker",
    task: "t9",
    coordinator: null,
    serves: { project: "android", task: "t1" },
  } as never);
  expect(sessions.taskWorks("lead")).toBe(false);
});

it("folds reactions out of the transcript onto the messages they count back to, both ways", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "idle" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix the sync", from: "person" },
    { kind: "reacted", back: 1, emoji: "👀", by: "agent" },
    { kind: "assistant_text", text: "Fixed." },
  ]);
  await sessions.loadTranscript("s1");
  const [asked, answer] = sessions.transcripts.get("s1") ?? [];
  if (!asked || !answer) throw new Error("no messages");
  expect(sessions.transcripts.get("s1")).toHaveLength(2);
  expect(sessions.reactionsOf("s1", asked)).toEqual([{ emoji: "👀", by: "agent" }]);

  await sessions.react("s1", answer, "👍", true);
  expect(core.calls.at(-1)).toMatchObject({
    method: "agents.react",
    params: { seq: 3, emoji: "👍", on: true },
  });
  expect(sessions.reactionsOf("s1", answer)).toEqual([{ emoji: "👍", by: "person" }]);
  await sessions.react("s1", answer, "👍", false);
  expect(sessions.reactionsOf("s1", answer)).toEqual([]);
  expect(sessions.transcripts.get("s1")).toHaveLength(2);
});

it("shows the whole text of a watched session: what was written before, then each new piece once", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "working" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  const delta = (text: string, seq: number) =>
    core.emit({ type: "agents.text_delta", data: { session: "s1", text, seq } });
  // Not watched: the core sends the first piece only, which says the agent writes.
  delta("Reading", 1);
  core.written.set("s1", { text: "Reading the code", seq: 3 });
  const unwatch = sessions.watchText("s1");
  await Promise.resolve();
  // A piece that came after the core read the text, before its answer.
  delta(".", 4);
  await answered();
  expect(sessions.partial.get("s1")).toBe("Reading the code.");
  delta(" the code", 3);
  delta(" Done", 5);
  expect(sessions.partial.get("s1")).toBe("Reading the code. Done");
  expect(core.sent("agents.watch_text").map((c) => c.params.sessions)).toEqual([["s1"]]);
  unwatch();
  await answered();
  expect(core.sent("agents.watch_text").map((c) => c.params.sessions)).toEqual([["s1"], []]);
});

it("drops an answer to a watch that its message overtook", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "working" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  core.written.set("s1", { text: "Half a sentence", seq: 2 });
  sessions.watchText("s1");
  await Promise.resolve();
  core.message("s1", { kind: "assistant_text", text: "Half a sentence, whole." });
  await answered();
  expect(sessions.partial.has("s1")).toBe(false);
});

/** Once the fake core's answers in flight have arrived. */
const answered = () => new Promise((resolve) => setTimeout(resolve));

it("says why a queued session has not started: the limit and its place in line, or the computer's load", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix sync", { state: "working" });
  core.addSession("p1", "Guest sign-in", { state: "queued" });
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  expect(sessions.whyQueued("s1")).toBeNull();
  const room = { working: 1, limit: 1, queued: 1, research_working: 0, research_limit: 2, waiting: ["s2"] };
  sessions.capacity.set("p1", room);
  expect(sessions.whyQueued("s2")).toBe(
    "1 agent already works, the most Settings allow; it starts when one finishes. It is 1st in line.",
  );
  sessions.pressure.set("p1", "low_memory");
  expect(sessions.whyQueued("s2")).toBe("The computer is low on memory; it starts when some frees up.");
});

/** A task led by a coordinator with two parts in their own copies, all stopped. */
function ledTask(core: FakeAgentCore): { lead: string; parts: string[] } {
  const lead = core.addSession("p1", "Find the bug", { state: "stopped" }).id;
  const parts = ["Find the cause", "Fix the loader"].map((title) => {
    const info = core.addSession("p1", title, { state: "stopped" });
    info.mode = "isolated";
    return info.id;
  });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead,
    workers: parts.map((session, i) => ({
      session,
      name: `part-${i}`,
      branch: `ovra/t1/part-${i}`,
      worktree: `/wt/t1/part-${i}`,
      kept: null,
    })),
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  return { lead, parts };
}

it("archives and brings back a part only with its whole task, however it got there", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const { lead, parts } = ledTask(core);
  const [first, second] = parts as [string, string];
  // As on the owner's Mac: the lead was archived, one of its parts was saved as not archived.
  localStorage.setItem("ovra.agents.closed.p1", JSON.stringify([lead, first]));
  const sessions = new AgentSessions(core);
  await sessions.load("p1");
  // The part follows its lead: no part stands alone in the list without its task.
  expect(sessions.shown("p1").map((s) => s.id)).toEqual([]);
  expect(JSON.parse(localStorage.getItem("ovra.agents.closed.p1") ?? "[]")).toEqual([lead, first, second]);

  // Bringing a part back brings back its task with every part.
  sessions.reopen(second);
  expect(sessions.shown("p1").map((s) => s.id)).toEqual([lead, first, second]);

  // Archiving from a part's page archives its task.
  await sessions.close(first);
  expect(sessions.shown("p1").map((s) => s.id)).toEqual([]);

  // A part that works again shows again, with its task.
  core.status(second, { state: "working" });
  expect(sessions.shown("p1").map((s) => s.id)).toEqual([lead, first, second]);
  // While a part works its task cannot be archived; the menus offer no Archive then.
  expect(sessions.canClose(first)).toBe(true);
  core.status(lead, { state: "working" });
  expect(sessions.canClose(first)).toBe(false);
});
