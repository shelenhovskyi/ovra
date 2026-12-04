import { flushSync, mount, unmount } from "svelte";
import { afterAll, afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { browserPicks } from "../browser/picks.svelte";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { RESULT_MS } from "./footer";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;

// jsdom lays nothing out: the answered box is given a height for the result line to hold.
const offsetHeight = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "offsetHeight");
Object.defineProperty(HTMLElement.prototype, "offsetHeight", { configurable: true, get: () => 120 });

afterAll(() => {
  if (offsetHeight) Object.defineProperty(HTMLElement.prototype, "offsetHeight", offsetHeight);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
  vi.useRealTimers();
});

async function settle(ms = 0) {
  flushSync();
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

it("asks in the footer, then puts a focused result line where Allow was", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Upgrade sqlx", { state: "waiting_for_approval" });
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "cargo sqlx migrate run" },
    title: null,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();

  const card = document.querySelector("[data-testid=task-footer] .box");
  expect(card?.textContent).toContain("cargo sqlx migrate run");
  // The composer waits until the request is answered.
  expect(document.querySelector("#task-message")).toBeNull();
  const allow = [...(card?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.startsWith("Allow"));
  await settle(ARM_MS);
  allow?.click();
  await settle();

  expect(core.sent("permissions.answer").map((c) => c.params.decision)).toEqual(["allow"]);
  const box = document.querySelector("[data-testid=task-footer] .box");
  expect(box?.querySelector("button")).toBeNull();
  const result = box?.querySelector("[role=status]");
  expect(result?.textContent).toBe("Allowed once. A command that ran cannot be undone.");
  expect(document.activeElement).toBe(result);
  // The line holds the approval's place for a moment: nothing to press lands where Allow was...
  const held = box?.querySelector<HTMLElement>(".result");
  expect(held?.style.minHeight).toBe("120px");
  expect(document.querySelector("[data-testid=task-composer]")).toBeNull();
  // ...then the task, still running, takes messages again: the field comes back under the line.
  await settle(RESULT_MS);
  expect(held?.style.minHeight).toBe("");
  expect(document.querySelector("[data-testid=task-composer]")).not.toBeNull();
  expect(result?.isConnected).toBe(true);
});

it("leaves the field away under a result line once the task has ended", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Upgrade sqlx", { state: "stopped" });
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle(ARM_MS);
  [...document.querySelectorAll<HTMLButtonElement>("[data-testid=task-footer] button")]
    .find((b) => b.textContent?.startsWith("Allow"))
    ?.click();
  await settle(RESULT_MS);
  expect(document.querySelector("[data-testid=task-footer] [role=status]")).not.toBeNull();
  expect(document.querySelector("[data-testid=task-composer]")).toBeNull();
});

it("says a saved rule was saved when the person pressed Always allow, not Allowed once", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Run the tests", { state: "waiting_for_approval" });
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "npm test" },
    title: null,
    call: { kind: "execute", command: "npm test" },
    always: { tool: "Bash", match: "npm test", action: "auto", exact: true },
  } as Parameters<typeof core.ask>[0]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle(ARM_MS);
  document.querySelector<HTMLButtonElement>("[data-testid=approval-always]")?.click();
  await settle();

  expect(core.sent("permissions.answer")[0]?.params).toMatchObject({ decision: "allow", always: true });
  const result = document.querySelector("[data-testid=task-footer] .box [role=status]");
  expect(result?.textContent).toContain("Allowed and saved");
});

it("sends under 'N parts wait for review' to a lead that stopped, and offers no field to one that cannot go on", async () => {
  for (const resumable of [true, false]) {
    const core = new FakeAgentCore();
    const lead = core.addSession("p1", "Take in the feedback", { state: "stopped" });
    lead.resumable = resumable;
    const parts = ["docs", "tests"].map((name) => ({ name, info: core.addSession("p1", name, { state: "idle" }) }));
    core.tasks.push({
      id: "t1",
      project: "p1",
      coordinator: lead.id,
      workers: parts.map(({ name, info }) => ({
        session: info.id,
        name,
        branch: `ovra/t1/${name}`,
        worktree: `/wt/${name}`,
        kept: null,
      })),
      limits: { max_workers: 3, budget_micro_usd: null },
      spent_micro_usd: 0,
    });
    core.reviews = parts.map(({ info }, i) => review(`r${i}`, { session: info.id, files: [change("NOTES.md")] }));
    const workspace = new Workspace();
    workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    await agentSessions(core).show("p1");
    await reviewInbox(core).show("p1");
    app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
    flushSync();
    await Promise.resolve();
    flushSync();
    expect(document.querySelector("[data-testid=task-footer]")?.getAttribute("data-box")).toBe("parts-review");
    const field = document.querySelector<HTMLTextAreaElement>("#task-message");
    if (!resumable) {
      expect(field).toBeNull();
    } else {
      const send = document.querySelector<HTMLButtonElement>("[data-testid=task-composer] button[type=submit]");
      expect(send?.disabled).toBe(true);
      if (field) {
        field.value = "go on";
        field.dispatchEvent(new Event("input"));
      }
      flushSync();
      expect(send?.disabled).toBe(false);
      send?.click();
      await Promise.resolve();
      expect(core.sent("agents.resume").map((c) => c.params)).toEqual([{ session: lead.id, prompt: "go on" }]);
    }
    unmount(app);
    app = null;
    document.body.replaceChildren();
  }
});

it("answers a part's one request in the task's footer, and sends several to Parts", async () => {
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
  const bash = (id: string, command: string) =>
    core.ask({
      id,
      session: part.id,
      project: "p1",
      tool: "Bash",
      input: { command },
      title: null,
      call: { kind: "execute", command },
    } as Parameters<typeof core.ask>[0]);
  bash("q1", "npm test");
  bash("q2", "npm run lint");
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  const queue = approvalQueue(core);
  await queue.load();
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();

  // Two requests: how many, and Open Parts, where each is answered.
  const asks = () => document.querySelector("[data-testid=task-parts-ask]");
  const buttons = () => [...(asks()?.querySelectorAll("button") ?? [])].map((b) => b.textContent?.trim());
  expect(asks()?.textContent).toContain("tests wants 2 approvals.");
  expect(buttons()).toEqual(["Open Parts"]);

  // One request: what it asks in one line, Details, Deny and Allow once; no Always allow.
  await queue.answer("q2", "deny");
  await settle();
  expect(asks()?.textContent).toContain("tests");
  expect(asks()?.textContent).toContain("npm test");
  expect(buttons()).toEqual(["Details", "Deny", "Allow once"]);
  const allow = [...(asks()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Allow once");
  // Not armed yet: a press meant for something else never answers.
  allow?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params.id)).toEqual(["q2"]);
  await settle(ARM_MS);
  allow?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => [c.params.id, c.params.decision])).toEqual([
    ["q2", "deny"],
    ["q1", "allow"],
  ]);
  const result = document.querySelector("[data-testid=task-footer] .box [role=status]");
  expect(result?.textContent).toBe("Allowed once. A command that ran cannot be undone.");
});

it("takes a line the Preview asks for into the field, after what is there", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the header", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const field = document.querySelector<HTMLTextAreaElement>("#task-message");
  if (!field) throw new Error("no field");
  field.value = "Also the footer";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  browserPicks(core).ask("s1", "Fix the errors the page pg1 logged in its console (browser_console).");
  await settle();
  expect(field.value).toBe("Also the footer\n\nFix the errors the page pg1 logged in its console (browser_console).");
  expect(document.activeElement).toBe(field);
  expect(browserPicks(core).asks.size).toBe(0);
});

it("says whose question an answer went to when a part asked it", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Check CR tasks", { state: "idle" });
  const part = core.addSession("p1", "Manual run", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [{ session: part.id, name: "manual-run", branch: "ovra/t1/m", worktree: "/wt/t1/m", kept: null }],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b47",
      author: { kind: "worker", name: "manual-run" },
      body: { kind: "question", to: { kind: "person" }, text: "Set the amount to 3 and answer Done." },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  const field = document.querySelector<HTMLTextAreaElement>("#task-answer");
  if (!field) throw new Error("no answer field");
  field.value = "Done";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  document.querySelector<HTMLFormElement>("[data-testid=task-question]")?.requestSubmit();
  await settle();
  expect(core.sent("board.answer")[0]?.params).toMatchObject({ task: "t1", question: "b47", text: "Done" });
  const result = document.querySelector("[data-testid=task-footer] .box [role=status]");
  expect(result?.textContent).toBe("Answered manual-run: Done");
});
