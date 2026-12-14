import { flushSync, mount, unmount } from "svelte";
import { afterAll, afterEach, beforeAll, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { CHECK_MS, claudeSignIn } from "../agents/setup/sign-in.svelte";
import { ARM_MS, approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { browserPicks } from "../browser/picks.svelte";
import { change, review } from "../inbox/fake-review";
import { reviewInbox } from "../inbox/reviews.svelte";
import { CoreError } from "../lib/transport";
import { Workspace } from "../shell/workspace.svelte";
import { handleOpenTerminalIn, type OpenIn } from "../terminal/open-in";
import { RESULT_MS } from "./footer";
import { resetTaskReplies } from "./open-task.svelte";
import { SheetFooter } from "./sheet-footer.svelte";
import TestHost from "./TestHost.svelte";

// Reply drafts are kept for the whole window; files that ran before this one
// in the same worker (a `just gate` subset orders them differently) may have
// left one in a task's box.
beforeAll(() => {
  localStorage.removeItem("ovra.task.drafts");
  resetTaskReplies();
});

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

it("asks in the footer, and Allow once leaves no line behind: the reply box takes its place", async () => {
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
  // The field stays under the request (owner, 2026-12-04): the person may talk to the agent first.
  expect(document.querySelector("#task-message")).not.toBeNull();
  const allow = [...(card?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.startsWith("Allow"));
  await settle(ARM_MS);
  allow?.click();
  await settle();

  expect(core.sent("permissions.answer").map((c) => c.params.decision)).toEqual(["allow"]);
  // Nothing to undo and the command shows in the conversation: no line says it (owner, 2026-12-08).
  expect(document.querySelector("[data-testid=task-footer] [role=status]")).toBeNull();
  expect(document.querySelector("[data-testid=task-footer] .box button")).toBeNull();
  expect(document.querySelector("[data-testid=task-composer]")).not.toBeNull();
  // The focus is never left on the page.
  expect(document.activeElement).not.toBe(document.body);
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

it("answers each request of the parts in the task's footer, one row each", async () => {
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

  // Each request in its own row: the part, what it asks, Details, Deny and Allow once; no Always allow.
  const asks = () => document.querySelector("[data-testid=task-parts-ask]");
  const rows = () => [...(asks()?.querySelectorAll<HTMLElement>("[data-testid=parts-ask-row]") ?? [])];
  const buttons = (row?: HTMLElement) => [...(row?.querySelectorAll("button") ?? [])].map((b) => b.textContent?.trim());
  expect(rows().map((r) => r.textContent?.includes("npm test") || r.textContent?.includes("npm run lint"))).toEqual([
    true,
    true,
  ]);
  expect(buttons(rows()[0])).toEqual(["Details", "Deny", "Allow once"]);
  // One primary: the first row's Allow; the rest are plain until they move up.
  const primaries = () => rows().map((r) => r.querySelectorAll("button.primary").length);
  expect(primaries()).toEqual([1, 0]);
  const press = (row: HTMLElement | undefined, label: string) =>
    [...(row?.querySelectorAll("button") ?? [])].find((b) => b.textContent === label)?.click();
  // Not armed yet: a press meant for something else never answers.
  press(rows()[1], "Deny");
  await settle();
  expect(core.sent("permissions.answer")).toEqual([]);
  await settle(ARM_MS);
  press(rows()[1], "Deny");
  await settle();
  expect(rows()).toHaveLength(1);
  press(rows()[0], "Allow once");
  await settle();
  expect(core.sent("permissions.answer").map((c) => [c.params.id, c.params.decision])).toEqual([
    ["q2", "deny"],
    ["q1", "allow"],
  ]);
  expect(document.querySelector("[data-testid=task-footer] .box [role=status]")).toBeNull();
  // Past three, the rest are a count and Open next.
  for (const n of [3, 4, 5, 6]) bash(`q${n}`, `step ${n}`);
  await settle(RESULT_MS);
  expect(rows()).toHaveLength(3);
  expect(asks()?.textContent).toContain("1 more request");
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

it("answers a part's question in words on its card, with no line above the reply box", async () => {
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
  document.querySelector<HTMLButtonElement>("[data-testid=task-ask-words]")?.click();
  await settle();
  const field = document.querySelector<HTMLTextAreaElement>("#task-answer-b47");
  if (!field) throw new Error("no answer field");
  field.value = "Done";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  field.form?.requestSubmit();
  await settle();
  expect(core.sent("board.answer")[0]?.params).toMatchObject({ task: "t1", question: "b47", text: "Done" });
  // No "Answered" line above the reply box: the answered card in the conversation says it (owner, 2026-12-08).
  expect(document.querySelector("[data-testid=task-footer] .box [role=status]")).toBeNull();
});

it("numbers each question for the person at the end of the conversation, answers one by a button or in words, and keeps the field to talk", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Run the CR flow", { state: "idle" });
  const part = core.addSession("p1", "manual-run", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [
      { session: part.id, name: "manual-run", branch: "ovra/manual-run", worktree: "/w/manual-run", kept: null },
    ],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const question = (id: string, text: string, more: Record<string, unknown> = {}) => ({
    id,
    author: { kind: "worker" as const, name: "manual-run" },
    body: { kind: "question" as const, to: { kind: "person" as const }, text, ...more },
  });
  core.boards.set("t1", [
    // An action: its own title, Done and what to press when it cannot be done.
    question("b1", "Sign in as test2 on the simulator. It signs the other account out.", {
      title: "Sign in on the simulator",
      done: "Signed in",
      fallback: "Skip",
    }),
    question("b2", "How do you start simulators? Xcode or the command line?", {
      options: ["Xcode", "Command line"],
      recommended: 0,
    }),
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle();

  const cards = [...document.querySelectorAll<HTMLElement>("[data-testid=task-ask]")];
  expect(cards.map((c) => c.querySelector(".ask")?.textContent)).toEqual([
    "1. Sign in on the simulator",
    "2. How do you start simulators?",
  ]);
  // As on macOS: "Other" first, the main button rightmost.
  expect([...(cards[0]?.querySelectorAll(".options button") ?? [])].map((b) => b.textContent)).toEqual([
    "Other",
    "Skip",
    "Signed in",
  ]);
  // Options: the compact list the Coordinator shows too, the suggested one ticked and said in words (SR-3).
  const options = [...(cards[1]?.querySelectorAll("[data-testid=choices] button") ?? [])];
  expect(options.map((b) => b.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "A Xcode Suggested",
    "B Command line",
    "Other answer",
  ]);
  expect(cards[0]?.querySelector(".asker")?.textContent).toBe("manual-run");
  // Not pinned above the reply box (owner, 2026-12-08): they stand in the conversation where they were asked (owner, 2026-12-09).
  expect(cards.every((c) => c.closest("[data-testid=task-conversation] li.waits-at"))).toBe(true);
  expect(document.querySelector("[data-testid=task-footer] [data-testid=task-ask]")).toBeNull();
  // The field to talk to the agent stays under the questions.
  expect(document.querySelector("#task-message")).not.toBeNull();
  // Words: the card opens its own field.
  cards[1]?.querySelector<HTMLButtonElement>("[data-testid=choices-other]")?.click();
  await settle();
  const field = document.querySelector<HTMLTextAreaElement>("#task-answer-b2");
  if (!field) throw new Error("no answer field");
  field.value = "From Xcode, then";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  // Words on one card stay there while another card's field opens (owner, 2026-12-09).
  cards[0]?.querySelector<HTMLButtonElement>("[data-testid=task-ask-words]")?.click();
  await settle();
  expect(document.querySelector<HTMLTextAreaElement>("#task-answer-b1")?.value).toBe("");
  expect(document.querySelector<HTMLTextAreaElement>("#task-answer-b2")?.value).toBe("From Xcode, then");
  cards[0]?.querySelector<HTMLButtonElement>("[data-testid=task-ask-done]")?.click();
  await settle();
  // And while the conversation redraws after another card's answer.
  expect(document.querySelector<HTMLTextAreaElement>("#task-answer-b2")?.value).toBe("From Xcode, then");
  // No result line above the reply box; the card that still waits stays in place.
  expect(document.querySelector("[data-testid=task-footer]")?.getAttribute("data-box")).not.toBe("result");
  expect(document.querySelectorAll("[data-testid=task-ask]")).toHaveLength(1);
  // The focus stays in the card that still waits (its field was open), never the page (SR-2).
  expect(document.activeElement?.closest("[data-testid=task-ask]")).not.toBeNull();
  vi.advanceTimersByTime(RESULT_MS);
  await settle();
  // Escape closes the words (they stay for Other answer) and brings the options back.
  document
    .querySelector<HTMLTextAreaElement>("#task-answer-b2")
    ?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  await settle();
  document.querySelector<HTMLButtonElement>("[data-testid=task-ask] [data-choice='1']")?.click();
  await settle();
  // The last one answered: the focus lands in the reply box, never the page.
  expect(document.activeElement?.id).toBe("task-message");
  expect(core.sent("board.answer").map((c) => [c.params.question, c.params.text])).toEqual([
    ["b1", "Signed in"],
    ["b2", "Command line"],
  ]);
});

it("shows no result line once its task has closed before the answer came back", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Upgrade sqlx", { state: "waiting_for_approval" });
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "ls" }, title: null });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  await approvalQueue(core).load();
  let release = () => {};
  const call = core.call.bind(core);
  core.call = (async (request) => {
    if (request.method === "permissions.answer") await new Promise<void>((done) => (release = done));
    return call(request);
  }) as typeof core.call;
  const answered = vi.spyOn(SheetFooter.prototype, "answer");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle(ARM_MS);
  const box = document.querySelector("[data-testid=task-footer] .box");
  [...(box?.querySelectorAll("button") ?? [])].find((b) => b.textContent?.startsWith("Allow"))?.click();
  await settle();
  if (app) unmount(app);
  app = null;
  release();
  await settle();
  // The footer's stores belong to the closed task: reading them now would be stale (Svelte's derived_inert).
  expect(core.sent("permissions.answer")).toHaveLength(1);
  expect(answered).not.toHaveBeenCalled();
  answered.mockRestore();
});

it("shows an agent's settings request with Apply, makes the change, and answers Applied", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Run the tests", { state: "idle" });
  lead.access = "edit_files";
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "The tests need to run.",
        must_answer: true,
        settings: [{ key: "task_access", level: "work_alone" }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle();
  const lines = [...document.querySelectorAll("[data-testid=settings-change]")].map((l) => l.textContent);
  expect(lines[0]).toContain("This task's access: Edit files → Work alone");
  // The risk stays beside Apply, in one quiet line.
  expect(document.querySelector("[data-testid=settings-change] .why")?.textContent).toBeTruthy();
  // A press as the card appears is not meant for it, as on approvals.
  document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]")?.click();
  await settle();
  expect(core.sent("agents.set_access")).toHaveLength(0);
  await settle(ARM_MS);
  document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]")?.click();
  await settle();
  await settle();
  expect(core.sent("agents.set_access")[0]?.params).toMatchObject({ session: lead.id, level: "work_alone" });
  expect(core.sent("board.answer")[0]?.params).toMatchObject({
    task: "t1",
    question: "b1",
    text: "Applied: This task's access: Edit files → Work alone.",
  });
});

it("shows a refused settings request on its card, and Not now answers Not applied", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Run the tests", { state: "idle" });
  lead.access = "edit_files";
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "The tests need to run.",
        must_answer: true,
        settings: [{ key: "task_access", level: "work_alone" }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle();
  const lines = [...document.querySelectorAll("[data-testid=settings-change]")].map((l) => l.textContent);
  expect(lines[0]).toContain("This task's access: Edit files → Work alone");
  // The risk stays beside Apply, in one quiet line.
  expect(document.querySelector("[data-testid=settings-change] .why")?.textContent).toBeTruthy();
  core.failNext.set("agents.set_access", new CoreError({ code: "bad_request", message: "refused" }));
  await settle(ARM_MS);
  document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]")?.click();
  await settle();
  await settle();
  // A refusal shows on the card, and nothing answers the question.
  expect(document.querySelector("[role=alert]")?.textContent).toBe("refused");
  expect(core.sent("board.answer")).toHaveLength(0);
  document.querySelector<HTMLButtonElement>("[data-testid=settings-decline]")?.click();
  await settle();
  expect(core.sent("board.answer")[0]?.params).toMatchObject({ task: "t1", question: "b1", text: "Not applied." });
});

it("offers Run once for a call Claude's check stopped, and answers with the person's approval", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Push the fix", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "Claude's check stopped a command.",
        must_answer: true,
        settings: [{ key: "once", action: "git push --force origin main", reason: "Force push to main" }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle();
  const yes = document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]");
  expect(yes?.textContent).toBe("Run once");
  expect(document.querySelector("[data-testid=settings-decline]")?.textContent).toBe("Don't run");
  await settle(ARM_MS);
  yes?.click();
  await settle();
  await settle();
  expect(core.sent("board.answer")[0]?.params).toMatchObject({
    task: "t1",
    question: "b1",
    text: "Applied: I approve this exact action: `git push --force origin main`.",
  });
});

// Owner 2026-12-11: a lead's spawn_agent stopped by Claude's check gets Run once and Always allow, never "edit Claude's settings".
it("offers Always allow for Ovra's own step Claude's check stopped, saving the project's rule and running it", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Reorganize files", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const action = 'mcp__ovra__spawn_agent {"name":"pins"}';
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "Claude's check stopped a step of this task. Let it run once?",
        must_answer: true,
        settings: [
          {
            key: "once",
            action,
            reason: "[Undermining Oversight]",
            text: "Réorganiser les fichiers",
            tool: "mcp__ovra__spawn_agent",
          },
        ],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle(ARM_MS);
  const card = document.querySelector("[data-testid=task-ask]");
  expect(card?.textContent).toContain("Start a part of this task");
  expect(card?.querySelector("[data-testid=once-text]")?.textContent).toBe("Réorganiser les fichiers");
  const always = document.querySelector<HTMLButtonElement>("[data-testid=settings-always]");
  expect(always?.textContent).toBe("Always allow");
  always?.click();
  await settle();
  await settle();
  const saved = core.sent("policy.set").at(-1)?.params as { policy: { rules: { tool: string; action: string }[] } };
  expect(saved.policy.rules).toContainEqual(
    expect.objectContaining({ tool: "mcp__ovra__spawn_agent", action: "auto" }),
  );
  expect(core.sent("board.answer")[0]?.params).toMatchObject({
    question: "b1",
    text: `Applied: I approve this exact action: \`${action}\`.`,
  });
});

// Owner 2026-12-09: on a task that stopped since, the card's buttons did nothing.
it("answers a stopped step of a task that stopped since and sets the task going again", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Check the page", { state: "stopped" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const action = "python3 -m http.server 8765";
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "Claude's check stopped a step of this task. Let it run once?",
        must_answer: true,
        settings: [{ key: "once", action, reason: "[Undermining Oversight]", summary: "Start a local web server" }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle(ARM_MS);
  const card = document.querySelector("[data-testid=task-ask]");
  expect(card?.textContent).toContain("Start a local web server");
  expect(card?.textContent).toContain("checks that watch what agents do");
  expect(card?.textContent).not.toContain("stopped");
  expect(card?.querySelector("[data-testid=once-details] code")?.textContent).toBe(action);
  const yes = document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]");
  expect(yes?.disabled).toBe(false);
  yes?.click();
  await settle();
  await settle();
  expect(core.sent("board.answer")[0]?.params).toMatchObject({ question: "b1" });
  expect(core.sent("agents.resume").map((c) => c.params)).toEqual([
    { session: lead.id, prompt: `I approve this exact action: \`${action}\`` },
  ]);
});

// Owner 2026-12-10: any agent may make a skill for all the person's projects, which they save on one press.
it("shows a personal skill's whole text on its card and saves it on Apply", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Make a Teamspace skill");
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const text = "---\nname: teamspace-api\ndescription: Call the Teamspace API\n---\nUse $TEAMSPACE_TOKEN.\n";
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "You asked for a Teamspace skill.",
        must_answer: true,
        settings: [{ key: "personal_skill", name: "teamspace-api", text }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle(ARM_MS);
  const card = document.querySelector("[data-testid=task-ask]");
  expect(card?.textContent).toContain("Save skill teamspace-api for all your projects");
  const details = card?.querySelector<HTMLDetailsElement>("[data-testid=skill-details]");
  expect(details?.open).toBe(true);
  expect(details?.querySelector("code")?.textContent).toBe(text);
  document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]")?.click();
  await settle();
  await settle();
  expect(core.sent("catalog.write_personal").map((c) => c.params)).toEqual([
    { project: "p1", path: "skills/teamspace-api/SKILL.md", text, expected_mtime_ms: null, create: true },
  ]);
  expect(core.sent("board.answer")[0]?.params).toMatchObject({
    question: "b1",
    text: "Applied: Saved skill teamspace-api in your own Claude folder.",
  });
});

it("offers no Apply for a settings request once its task stopped", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Run the tests", { state: "stopped" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "The sign-in check calls Apple's server.",
        must_answer: true,
        settings: [{ key: "site", site: { host: "appleid.apple.com" } }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await agentSessions(core).show("p1");
  taskBoards(core).watch("t1");
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: lead.id } });
  await settle();
  await settle(ARM_MS);
  const apply = document.querySelector<HTMLButtonElement>("[data-testid=settings-apply]");
  expect(document.querySelector("[data-testid=settings-ended]")?.textContent).toBe("Its task stopped.");
  expect(apply?.disabled).toBe(true);
  apply?.click();
  await settle();
  expect(core.sent("netproxy.set_allowlist")).toHaveLength(0);
});

it("signs a signed-out task in with one press: a terminal runs Claude's own sign-in, no command to copy", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix it", { state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "error", message: "Invalid API key · Please run /login" },
  ]);
  const [own] = core.accounts;
  if (own) own.setup = { ...own.setup, state: { state: "signed_out" } };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  await claudeAccounts(core).load("p1");
  const opened: [string, OpenIn | undefined][] = [];
  const stop = handleOpenTerminalIn((cwd, more) => void opened.push([cwd, more]));
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();

  const card = document.querySelector("[data-testid=task-signed-out]");
  expect(card?.textContent).not.toContain("Copy");
  const button = [...(card?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Sign in");
  button?.click();
  await settle();
  stop();
  expect(opened).toEqual([["", { run: "claude auth login" }]]);
  expect(workspace.side).toMatchObject({ open: true, tab: "terminal" });
  expect(button?.textContent).toBe("Waiting for sign-in…");
  // A second press while it waits adds no second send.
  button?.click();
  await settle();
  if (own) own.setup = { ...own.setup, state: { state: "ready" } };
  await settle(CHECK_MS);
  claudeSignIn(core).stop();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual(["Fix it"]);
});

it("stops waiting for a sign-in once the person starts the task again with another account", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix it", { state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "error", message: "Invalid API key · Please run /login" },
  ]);
  const [own] = core.accounts;
  if (own) own.setup = { ...own.setup, state: { state: "signed_out" } };
  core.accounts.push({
    account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
    setup: { ...core.setup },
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  await agentSessions(core).show("p1");
  await agentSessions(core).loadTranscript("s1");
  await claudeAccounts(core).load("p1");
  const stop = handleOpenTerminalIn(() => {});
  vi.useFakeTimers();
  app = mount(TestHost, { target: document.body, props: { transport: core, workspace, session: "s1" } });
  await settle();
  const buttons = () => [...document.querySelectorAll<HTMLButtonElement>("[data-testid=task-signed-out] button")];
  // Signing the task's own account back in is the main way on; the signed-in account is the quiet one.
  expect(buttons().map((b) => [b.textContent, b.classList.contains("primary")])).toEqual([
    ["Use Work", false],
    ["Sign in", true],
  ]);
  buttons()
    .find((b) => b.textContent === "Sign in")
    ?.click();
  await settle();
  buttons()
    .find((b) => b.textContent === "Use Work")
    ?.click();
  await settle();
  stop();
  // The default account signs in later: the request the other account took is not sent again.
  if (own) own.setup = { ...own.setup, state: { state: "ready" } };
  await settle(CHECK_MS * 2);
  claudeSignIn(core).stop();
  expect(core.sent("agents.send")).toEqual([]);
});
