import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { RESULT_MS } from "./footer";
import { openTask } from "./open-task.svelte";
import { SheetFooter } from "./sheet-footer.svelte";

afterEach(() => {
  vi.useRealTimers();
});

it("shows the task's request, then the answer's result line in its place, then the composer once the task moved on", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Upgrade sqlx", { state: "waiting_for_approval" });
  const sessions = agentSessions(core);
  await sessions.show("p1");
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "cargo sqlx migrate run" },
    title: null,
  });
  core.ask({ id: "q2", session: "s9", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  const task = openTask(core, {
    session: () => sessions.byId.get("s1") ?? null,
    focusReply: async () => undefined,
    openFile: () => undefined,
  });
  const footer = new SheetFooter(task, {
    sessions,
    approvals: approvalQueue(core),
    boards: taskBoards(core),
    inbox: reviewInbox(core),
    browsers: sessionBrowsers(core),
  });
  await new Promise((resolve) => setImmediate(resolve));
  // Only this task's request: another session's waits elsewhere.
  expect(footer.box.kind === "approval" && footer.box.request.id).toBe("q1");

  vi.useFakeTimers();
  footer.answer("Allowed");
  core.pending = [];
  core.emit({ type: "permissions.resolved", data: { id: "q1", decision: "allow" } });
  core.status("s1", { state: "working" });
  expect(footer.box).toEqual({ kind: "result", text: "Allowed" });
  vi.advanceTimersByTime(RESULT_MS);
  expect(footer.box.kind).toBe("composer");
});

it("keeps the composer while the agent still works on its changes, and shows the decision once it is idle", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Upgrade sqlx", { state: "working" });
  core.reviews = [review("r1", { session: "s1" })];
  const sessions = agentSessions(core);
  await sessions.show("p1");
  const inbox = reviewInbox(core);
  await inbox.show("p1");
  const task = openTask(core, {
    session: () => sessions.byId.get("s1") ?? null,
    focusReply: async () => undefined,
    openFile: () => undefined,
  });
  const footer = new SheetFooter(task, {
    sessions,
    approvals: approvalQueue(core),
    boards: taskBoards(core),
    inbox,
    browsers: sessionBrowsers(core),
  });
  // Keep would be refused while it works: no bar under its Thinking.
  expect(footer.box.kind).toBe("composer");
  core.status("s1", { state: "idle" });
  expect(footer.box.kind).toBe("decision");
});

it("says which parts want approval instead of repeating their request in the task's footer", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Split the parser", { state: "working" });
  const part = core.addSession("p1", "Tests", { state: "waiting_for_approval" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [{ session: part.id, name: "tests", branch: "ovra/t1/tests", worktree: "/wt/t1/tests", kept: null }],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const sessions = agentSessions(core);
  await sessions.show("p1");
  core.ask({ id: "q1", session: part.id, project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  const footerOf = (id: string) =>
    new SheetFooter(
      openTask(core, {
        session: () => sessions.byId.get(id) ?? null,
        focusReply: async () => undefined,
        openFile: () => undefined,
      }),
      {
        sessions,
        approvals: approvalQueue(core),
        boards: taskBoards(core),
        inbox: reviewInbox(core),
        browsers: sessionBrowsers(core),
      },
    );
  const task = footerOf(lead.id);
  const own = footerOf(part.id);
  await new Promise((resolve) => setImmediate(resolve));
  expect(task.box).toEqual({ kind: "parts-ask", parts: [part.id] });
  // The part's own conversation, on the side's Parts tab, holds the request.
  expect(own.box.kind === "approval" && own.box.request.id).toBe("q1");
});

it("asks for the site the task's own browser waits to open, with the same box as the Coordinator's list", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Read a page title", { state: "working" });
  const sessions = agentSessions(core);
  await sessions.show("p1");
  const task = openTask(core, {
    session: () => sessions.byId.get("s1") ?? null,
    focusReply: async () => undefined,
    openFile: () => undefined,
  });
  const footer = new SheetFooter(task, {
    sessions,
    approvals: approvalQueue(core),
    boards: taskBoards(core),
    inbox: reviewInbox(core),
    browsers: sessionBrowsers(core),
  });
  const ask = { page: "pg1", session: "s1", origin: "https://www.example.com" };
  // Another session's browser waits elsewhere.
  core.emit({ type: "browser.navigation_asked", data: { ...ask, page: "pg9", session: "s9" } });
  expect(footer.box.kind).toBe("composer");
  core.emit({ type: "browser.navigation_asked", data: ask });
  expect(footer.box).toEqual({ kind: "site", ask });
});
