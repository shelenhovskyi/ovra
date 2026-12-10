import { expect, it, vi } from "vitest";
import { asides } from "../agents/asides.svelte";
import { contextDrafts } from "../agents/context.svelte";
import { FakeAgentCore } from "../agents/fake-core";
import { providers } from "../agents/providers.svelte";
import { clipQuote, withQuote } from "../agents/quote";
import { agentSessions } from "../agents/sessions.svelte";
import { claudeAccounts } from "../agents/setup/claude-accounts.svelte";
import { CHECK_MS, GIVE_UP_MS, SignIn } from "../agents/setup/sign-in.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { browserPicks } from "../browser/picks.svelte";
import type { AgentStatus } from "../lib/protocol";
import { MAX_QUEUED } from "../lib/protocol/agents";
import { taskCommands } from "./commands.svelte";
import { OpenTask, partSetup } from "./open-task.svelte";

const settle = () => new Promise((resolve) => setImmediate(resolve));

/** The model of the project's first session, as the panel makes it, once the session list is in. */
async function openTask(core: FakeAgentCore) {
  const sessions = agentSessions(core);
  const focusReply = vi.fn(async () => undefined);
  const openFile = vi.fn();
  const task = new OpenTask({
    transport: core,
    sessions,
    boards: taskBoards(core),
    browsers: sessionBrowsers(core),
    picks: browserPicks(core),
    asides: asides(core),
    drafts: contextDrafts(core),
    names: providers(core),
    accounts: claudeAccounts(core),
    session: () => sessions.byId.get("s1") ?? null,
    focusReply,
    openFile,
  });
  await sessions.show("p1");
  if (core.transcripts.has("s1")) await sessions.loadTranscript("s1");
  await settle();
  return { task, focusReply, openFile, asides: asides(core), sessions };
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

it("stops a step or the session, and offers nothing to stop once the task is done", async () => {
  const core = session({ state: "working" });
  const { task } = await openTask(core);
  expect([task.busyAgent, task.stoppable]).toEqual([true, true]);
  await task.interrupt("s1");
  expect(core.sent("agents.interrupt").map((c) => c.params)).toEqual([{ session: "s1" }]);
  core.status("s1", { state: "idle" });
  expect([task.busyAgent, task.stoppable, task.canReply]).toEqual([false, false, true]);
  core.status("s1", { state: "working" });
  await task.stop("s1");
  expect(core.sent("agents.stop")).toHaveLength(1);
  core.status("s1", { state: "failed", message: "claude exited with code 1" });
  expect([task.stoppable, task.canReply, task.canQueue]).toEqual([false, false, false]);
});

it("resumes an ended session with the reply, and continues one Ovra's quit cut off", async () => {
  const core = session({ state: "stopped" });
  const [info] = core.sessions;
  if (info) Object.assign(info, { resumable: true, interrupted: true });
  const { task } = await openTask(core);
  task.reply = "  ";
  await task.resume();
  expect(core.sent("agents.resume")).toEqual([]);
  task.reply = "Carry on";
  await task.resume();
  expect(core.sent("agents.resume").map((c) => c.params)).toEqual([{ session: "s1", prompt: "Carry on" }]);
  expect(task.reply).toBe("");
  await task.resumeInterrupted("p1", "s1");
  expect(core.sent("agents.resume_interrupted").map((c) => c.params)).toEqual([{ project: "p1", session: "s1" }]);
  expect(task.error).toBeNull();
});

it("retries the last request after a failed turn: as a reply while idle, by resuming once ended", async () => {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix the login", from: "person" },
    { kind: "error", message: "overloaded" },
  ]);
  const { task } = await openTask(core);
  expect(task.lastAsk).toBe("Fix the login");
  task.retryTurn?.();
  await settle();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual(["Fix the login"]);

  core.status("s1", { state: "stopped" });
  expect(task.retryTurn).toBeUndefined();
  const [info] = core.sessions;
  if (info) info.resumable = true;
  await agentSessions(core).show("p1");
  task.retryTurn?.();
  await settle();
  expect(core.sent("agents.resume").map((c) => c.params)).toEqual([{ session: "s1", prompt: "Fix the login" }]);
});

it("says the account is signed out, offers another signed-in one, and no retry", async () => {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "error", message: "Invalid API key · Please run /login" },
  ]);
  const [own] = core.accounts;
  core.accounts.push({
    account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
    setup: { ...core.setup },
  });
  if (own) own.setup = { ...own.setup, state: { state: "signed_out" } };
  const { task } = await openTask(core);
  await claudeAccounts(core).load("p1");
  expect(task.signedOut).toBe("Invalid API key · Please run /login");
  expect(task.fallback?.account.id).toBe("work");
  expect(task.retryTurn).toBeUndefined();
});

/** A task whose default account signed out, with the person's last request. */
async function signedOut(state: "signed_out" | "signed_out_in_sandbox") {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "error", message: "Invalid API key · Please run /login" },
  ]);
  const [own] = core.accounts;
  if (own) own.setup = { ...own.setup, state: { state } };
  const opened = await openTask(core);
  await claudeAccounts(core).load("p1");
  return { core, ...opened };
}

it("signs in with one press in a terminal, then asks the last request again by itself", async () => {
  const { core, task } = await signedOut("signed_out");
  const terminal = vi.fn();
  const signIn = new SignIn(claudeAccounts(core));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  try {
    expect(signIn.command(null)).toBe("claude auth login");
    signIn.start(null, terminal, () => task.askAgain?.());
    expect(terminal).toHaveBeenCalledWith("claude auth login");
    expect(signIn.waiting(null)).toBe(true);
    // Not signed in yet: Ovra checks again and waits.
    await vi.advanceTimersByTimeAsync(CHECK_MS);
    expect(core.sent("agents.send")).toEqual([]);
    const [own] = core.accounts;
    if (own) own.setup = { ...own.setup, state: { state: "ready" } };
    await vi.advanceTimersByTimeAsync(CHECK_MS);
    await settle();
    expect(signIn.waiting(null)).toBe(false);
    expect(core.sent("agents.send").map((c) => c.params.text)).toEqual(["Fix it"]);
  } finally {
    signIn.stop();
    vi.useRealTimers();
  }
});

it("gives up checking after ten minutes, and signs a sandboxed account in through Ovra", async () => {
  const { core, task } = await signedOut("signed_out");
  const signIn = new SignIn(claudeAccounts(core));
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  try {
    signIn.start(
      null,
      () => {},
      () => task.askAgain?.(),
    );
    await vi.advanceTimersByTimeAsync(GIVE_UP_MS + CHECK_MS);
    expect(signIn.waiting(null)).toBe(false);
  } finally {
    vi.useRealTimers();
  }
  expect(core.sent("agents.send")).toEqual([]);

  const sandboxed = await signedOut("signed_out_in_sandbox");
  const terminal = vi.fn();
  const inOvra = new SignIn(claudeAccounts(sandboxed.core));
  expect(inOvra.command(null)).toBeNull();
  inOvra.start(null, terminal, () => sandboxed.task.askAgain?.());
  await settle();
  expect(terminal).not.toHaveBeenCalled();
  expect(sandboxed.core.sent("agents.sign_in").map((c) => c.params)).toEqual([{ account: "default" }]);
  expect(sandboxed.core.sent("agents.send").map((c) => c.params.text)).toEqual(["Fix it"]);
});

it("signs one account in at a time: another account's press neither waits with it nor goes on when it is ready", async () => {
  const { core } = await signedOut("signed_out");
  core.accounts.push({
    account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
    setup: { ...core.setup, state: { state: "signed_out" } },
  });
  await claudeAccounts(core).load("p1");
  const signIn = new SignIn(claudeAccounts(core));
  const terminal = vi.fn();
  const own = vi.fn();
  const other = vi.fn();
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  try {
    signIn.start(null, terminal, own);
    signIn.start("work", terminal, other);
    expect(terminal).toHaveBeenCalledTimes(1);
    expect(signIn.waiting("work")).toBe(false);
    const [first] = core.accounts;
    if (first) first.setup = { ...first.setup, state: { state: "ready" } };
    await vi.advanceTimersByTimeAsync(CHECK_MS);
    expect([own.mock.calls.length, other.mock.calls.length]).toEqual([1, 0]);
  } finally {
    signIn.stop();
    vi.useRealTimers();
  }
});

/** A direct session with two turns to go back to. */
function twoTurns(): FakeAgentCore {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Write one", from: "person" },
    { kind: "assistant_text", text: "Wrote one." },
    { kind: "user_text", text: "Write two", from: "person" },
  ]);
  core.checkpoints = [
    { turn: 2, at_ms: 2, message: "Write two", files_changed: 1 },
    { turn: 1, at_ms: 1, message: "Write one", files_changed: 1 },
  ];
  core.wentBack = { restored: ["two.txt"], conflicts: [] };
  return core;
}

it("goes back to a message: its text returns to the box, the result shows, and Undo puts the files back", async () => {
  const core = twoTurns();
  const { task, focusReply } = await openTask(core);
  expect(task.goesBack).toBe(true);
  task.watchCheckpoints();
  await settle();
  expect(task.checkpoints).toEqual(new Set([1, 2]));

  await task.goBack(2, "Write two");
  expect(core.sent("agents.go_back").at(-1)?.params).toEqual({ session: "s1", turn: 2 });
  expect(task.reply).toBe("Write two");
  expect(focusReply).toHaveBeenCalledOnce();
  expect(task.wentBackLine).toBe("Set back: two.txt.");

  await task.undoGoBack();
  expect(core.sent("agents.undo_go_back")).toHaveLength(1);
  expect(task.wentBackLine).toBe("Put back: two.txt.");
  // A draft in the box stays when going back again.
  task.reply = "draft";
  await task.goBack(1, "Write one");
  expect(task.reply).toBe("draft");
});

it("stops a running turn before going back, and Send from here goes back and sends the new words", async () => {
  const core = twoTurns();
  const { task } = await openTask(core);
  core.status("s1", { state: "working" });
  const going = task.goBack(2, "Write two");
  await settle();
  expect(core.sent("agents.interrupt")).toHaveLength(1);
  expect(core.sent("agents.go_back")).toHaveLength(0);
  core.status("s1", { state: "idle" });
  await going;
  expect(core.sent("agents.go_back").at(-1)?.params).toEqual({ session: "s1", turn: 2 });

  await task.sendFrom(1, "Write uno");
  expect(core.sent("agents.go_back").at(-1)?.params).toEqual({ session: "s1", turn: 1 });
  expect(core.sent("agents.send").at(-1)?.params).toMatchObject({ session: "s1", text: "Write uno" });
});

it("drops the turns that come after the panel closed or asked again", async () => {
  const { task } = await openTask(twoTurns());
  const stop = task.watchCheckpoints();
  stop?.();
  await settle();
  expect(task.checkpoints).toBeUndefined();
});

it("offers no going back in a task's coordinator, and asks for no checkpoints there", async () => {
  const core = twoTurns();
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: "s1",
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const { task } = await openTask(core);
  expect(task.goesBack).toBe(false);
  // It only reads, but a `!` command is the person's own: it runs there too (owner 2026-12-06).
  task.reply = "!ls";
  expect([task.canCommand, task.command]).toEqual([true, "ls"]);
  task.watchCheckpoints();
  expect(core.sent("agents.checkpoints")).toHaveLength(0);
  expect(task.checkpoints).toBeUndefined();
});

it("saves an idle research answer as a doc under a free name, and opens it", async () => {
  const core = session({ state: "working" });
  const [info] = core.sessions;
  if (info) info.mode = "research";
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Why", from: "person" },
    { kind: "assistant_text", text: "Because." },
  ]);
  const day = new Date().toISOString().slice(0, 10);
  core.files.set(`docs/research/${day}-why.md`, "old");
  const { task, openFile } = await openTask(core);
  // Still working: no report yet.
  expect(task.report).toBeNull();
  core.status("s1", { state: "idle" });
  expect([task.report, task.question, task.saved]).toEqual(["Because.", "Why", null]);

  await task.saveReport();
  const path = `docs/research/${day}-why-2.md`;
  expect(core.files.get(`docs/research/${day}-why.md`)).toBe("old");
  expect(core.files.get(path)).toBe("# Why\n\nBecause.\n");
  expect(openFile).toHaveBeenCalledWith(path);
  expect(task.saved).toBe(path);
  // A new answer is another report, not saved yet.
  core.message("s1", { kind: "assistant_text", text: "And more." });
  expect(task.saved).toBeNull();
});

it("starts one agent in its own copy for each picked item of a report, and lists none while it works", async () => {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Find bugs", from: "person" },
    {
      kind: "assistant_text",
      text: "Found three.\n\n## Ready to start\n1. Race in watch.rs\n2. Slow test\n3. Typo in README",
    },
  ]);
  const { task } = await openTask(core);
  expect(task.items.map((i) => i.title)).toEqual(["Race in watch.rs", "Slow test", "Typo in README"]);
  expect(task.report).toBeNull();
  await task.startItems([3, 1], { agent: "claude", account: null, model: null });
  expect(core.sent("orchestration.start").map((c) => [c.params.solo, c.params.prompt.split("\n")[0]])).toEqual([
    [true, 'Item 1 of the answer to "Find bugs":'],
    [true, 'Item 3 of the answer to "Find bugs":'],
  ]);
  expect(task.itemsStarted).toEqual([1, 3]);
  core.status("s1", { state: "working" });
  expect([task.items, task.itemsStarted]).toEqual([[], null]);
});

it("hands out a report's Ready to start items and puts its Needs you questions in the reply box", async () => {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Find bugs", from: "person" },
    {
      kind: "assistant_text",
      text: "Found four.\n\n## Needs you\n- Keep the old API?\n\n## Ready to start\n- Fix the race\n\n## All bugs\n1. Race\n2. Slow test\n3. Typo",
    },
  ]);
  const { task, focusReply } = await openTask(core);
  expect(task.items.map((i) => [i.n, i.title])).toEqual([[1, "Fix the race"]]);
  expect(task.canAnswer).toBe(true);
  task.reply = "First,";
  await task.answerInReply();
  // One question: the reply answers it, shown above the box as Reply does; the draft stays as it was.
  expect([task.quote, task.reply]).toEqual(["Keep the old API?", "First,"]);
  expect(focusReply).toHaveBeenCalled();
  // A second press adds nothing.
  await task.answerInReply();
  expect([task.quote, task.reply]).toEqual(["Keep the old API?", "First,"]);
});

it("makes a picked account the task's project's before its items start, whatever project was loaded", async () => {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Find bugs", from: "person" },
    { kind: "assistant_text", text: "Found two.\n\n## Ready to start\n1. Race in watch.rs\n2. Slow test" },
  ]);
  core.projectAccounts.set("p0", "work");
  await claudeAccounts(core).load("p0");
  const { task } = await openTask(core);
  await task.startItems([1], { agent: "claude", account: "work", model: null });
  const order = core.calls
    .map((c) => c.method)
    .filter((m) => m === "agents.set_project_account" || m === "orchestration.start");
  expect([order, core.projectAccounts.get("p1")]).toEqual([
    ["agents.set_project_account", "orchestration.start"],
    "work",
  ]);
});

it("names a task's parts, counts what waits for review and the files two parts change", async () => {
  const core = new FakeAgentCore();
  const coordinator = core.addSession("p1", "Write the notes", { state: "idle" });
  const docs = core.addSession("p1", "docs", { state: "idle" });
  const tests = core.addSession("p1", "tests", { state: "working" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: coordinator.id,
    workers: [docs, tests].map((w) => ({
      session: w.id,
      name: w.title,
      branch: `ovra/${w.title}`,
      worktree: `/w/${w.title}`,
      kept: null,
    })),
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const claim = (worker: string) => ({
    id: `b-${worker}`,
    author: { kind: "worker" as const, name: worker },
    body: { kind: "claim" as const, worker, paths: ["README.md"], note: "" },
  });
  core.boards.set("t1", [claim("docs"), claim("tests")]);
  const { task, sessions } = await openTask(core);
  taskBoards(core).watch("t1");
  await settle();
  expect([task.board, task.workerName(docs.id), task.workerName(coordinator.id)]).toEqual(["t1", "docs", undefined]);
  expect(task.partChanges.map((c) => [c.worker, c.active])).toEqual([
    ["docs", true],
    ["tests", true],
  ]);
  expect(task.overlaps).toBe(1);
  expect(task.waiting).toBe(0);
  // A titled part: the person reads its title, the board still matches its id.
  sessions.byId.set(docs.id, { ...docs, title: "Write the docs", named: true });
  expect([task.workerName(docs.id), task.partTitle("docs"), task.partTitle("tests"), task.partTitle("x")]).toEqual([
    "Write the docs",
    "Write the docs",
    "tests",
    undefined,
  ]);
  expect(task.partChanges.map((c) => c.worker)).toEqual(["docs", "tests"]);
});

it("says how a part's copy is prepared, and which copied files look like secrets, only while it is", async () => {
  const core = new FakeAgentCore();
  const coordinator = core.addSession("p1", "Write the notes", { state: "idle" });
  const docs = core.addSession("p1", "docs", { state: "preparing" });
  const progress = { step: 0, steps: 1, command: "pnpm install", log: [], failed: null };
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: coordinator.id,
    workers: [
      {
        session: docs.id,
        name: "docs",
        branch: "ovra/docs",
        worktree: "/w/docs",
        kept: null,
        setup: progress,
        included: [".env", "README.local.md"],
      },
    ],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const { sessions } = await openTask(core);
  const of = (id: string) => {
    const info = sessions.byId.get(id);
    return info ? partSetup(sessions, info) : undefined;
  };
  expect(of(docs.id)).toEqual({ progress, secrets: [".env"] });
  expect(of(coordinator.id)).toBeNull();
  core.status(docs.id, { state: "starting" });
  expect(of(docs.id)).toBeNull();
});

it("keeps each task's unsent reply with its task, and sends it only there", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Fix the login", { state: "idle" });
  core.addSession("p1", "Add tests", { state: "idle" });
  const sessions = agentSessions(core);
  let open = "s1";
  const task = new OpenTask({
    transport: core,
    sessions,
    boards: taskBoards(core),
    browsers: sessionBrowsers(core),
    picks: browserPicks(core),
    asides: asides(core),
    drafts: contextDrafts(core),
    names: providers(core),
    accounts: claudeAccounts(core),
    session: () => sessions.byId.get(open) ?? null,
    focusReply: vi.fn(async () => undefined),
    openFile: vi.fn(),
  });
  await sessions.show("p1");
  await settle();
  task.reply = "Please also undo the CSS change";
  open = "s2";
  await settle();
  expect(task.reply).toBe("");
  await task.send();
  expect(core.sent("agents.send")).toHaveLength(0);
  open = "s1";
  await settle();
  expect(task.reply).toBe("Please also undo the CSS change");
  await task.send();
  expect(core.sent("agents.send")[0]?.params).toMatchObject({ session: "s1" });
  expect(task.reply).toBe("");
});

it("sends from the composer to a lead that stopped while its parts wait: the message resumes it", async () => {
  const core = session({ state: "stopped" });
  const [info] = core.sessions;
  if (info) info.resumable = true;
  const { task } = await openTask(core);
  expect(task.canSend).toBe(false);
  task.reply = "go on";
  expect([task.canResume, task.canSend]).toEqual([true, true]);
  expect(task.sendLabel).toBe("Send");
  expect(task.sendTitle).toBe("Starts Claude again with this message");
  await task.send();
  await settle();
  expect(core.sent("agents.resume").map((c) => c.params)).toEqual([{ session: "s1", prompt: "go on" }]);
  expect([core.sent("agents.send"), core.sent("agents.queue")]).toEqual([[], []]);
  expect(task.reply).toBe("");

  // Added context cannot go with a message that resumes: it says so, and nothing is lost.
  core.status("s1", { state: "stopped" });
  if (info) info.resumable = true;
  await agentSessions(core).show("p1");
  await contextDrafts(core).add("p1", "s1", { kind: "file", path: "src/a.ts" });
  task.reply = "and this";
  expect(task.canSend).toBe(false);
  expect(task.sendTitle).toMatch(/Remove the added context first/);
  await task.send();
  expect(core.sent("agents.resume")).toHaveLength(1);
  expect(task.error).toMatch(/Remove the added context first/);
  expect(task.reply).toBe("and this");
});

it("takes no message for an ended session that cannot go on", async () => {
  const { task } = await openTask(session({ state: "failed", message: "claude exited with code 1" }));
  task.reply = "go on";
  expect([task.canResume, task.canSend]).toEqual([false, false]);
});

it("runs a reply that starts with ! as a command, and hides what was left out once a message goes", async () => {
  const core = session({ state: "idle" });
  const { task } = await openTask(core);
  const commands = taskCommands(core);
  expect(task.canCommand).toBe(true);
  task.reply = "!  pnpm test ";
  expect([task.command, task.sendLabel, task.canSend]).toEqual(["pnpm test", "Run", true]);
  await task.send();
  await settle();
  expect(core.sent("shell.run").map((c) => c.params)).toEqual([{ session: "s1", command: "pnpm test" }]);
  expect(core.sent("agents.send")).toEqual([]);
  expect(task.reply).toBe("");
  // One at a time.
  task.reply = "!ls";
  expect([task.commandRuns, task.canSend]).toEqual([true, false]);

  core.finishRun(1, { kind: "exited", code: 1 }, ["1 failed"]);
  await settle();
  expect(task.canSend).toBe(true);
  expect(commands.shown({ session: "s1" }).map((r) => [r.lines, r.to_agent])).toEqual([[["1 failed"], "waits"]]);
  await commands.leaveOut({ session: "s1" }, 1);
  await settle();
  expect(commands.shown({ session: "s1" }).map((r) => r.to_agent)).toEqual(["left_out"]);
  task.reply = "go on";
  expect(task.command).toBeNull();
  await task.send();
  await settle();
  expect(commands.shown({ session: "s1" })).toEqual([]);
});

it("runs ! as a command in a research task too: the command is the person's own", async () => {
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Read", { state: "idle" });
  info.mode = "research";
  const { task } = await openTask(core);
  task.reply = " ! ls";
  expect([task.canCommand, task.command, task.sendLabel]).toEqual([true, "ls", "Run"]);
});

it("keeps the last 400 lines of a long command, counting the rest", async () => {
  const core = session({ state: "idle" });
  await openTask(core);
  const commands = taskCommands(core);
  await commands.run({ session: "s1" }, "pnpm dev");
  for (let i = 0; i < 5; i++)
    core.emit({ type: "shell.output", data: { session: "s1", run: 1, lines: Array.from({ length: 100 }, () => "x") } });
  const [run] = commands.shown({ session: "s1" });
  expect([run?.lines.length, run?.dropped]).toEqual([400, 100]);
});

it("says when a task whose plan hit its limit goes on, and cancels that on request", async () => {
  const core = session({ state: "idle" });
  const info = core.sessions[0];
  if (info) info.plan_wait_ms = 99_000;
  const { task } = await openTask(core);
  expect(task.planWait).toBe(99_000);
  await task.cancelPlanWait();
  await settle();
  expect(core.sent("agents.cancel_plan_wait").map((c) => c.params)).toEqual([{ session: "s1" }]);
  expect(task.planWait).toBe(null);
});

it("starts a fresh report's Ready to start items by itself, once, and Undo stops them and offers them again", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Fix it", { state: "idle" });
  info.status_since_ms = Date.now();
  core.transcripts.set(info.id, [
    { kind: "user_text", text: "Fix the pins", from: "person" },
    {
      kind: "assistant_text",
      text: "Done with the first.\n\n## Ready to start\n1. Fix the baseline pin\n2. Fix the lock pin",
    },
  ]);
  const { task } = await openTask(core);
  const by = { agent: "claude" as const, account: null, model: null };
  await task.autoStartReady(by);
  expect(core.sent("orchestration.start")).toHaveLength(2);
  expect([task.itemsStarted, task.itemsAuto, task.canUndoItems]).toEqual([[1, 2], true, true]);
  // Asked again (the sheet's effect runs again), nothing more starts.
  await task.autoStartReady(by);
  expect(core.sent("orchestration.start")).toHaveLength(2);
  await task.undoItems();
  expect(core.sent("agents.stop")).toHaveLength(2);
  expect([task.itemsStarted, task.items.length]).toEqual([null, 2]);
  await task.autoStartReady(by);
  expect(core.sent("orchestration.start")).toHaveLength(2);
});

it("leaves an old report's Ready to start to the person's press", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const info = core.addSession("p1", "Fix it", { state: "idle" });
  info.status_since_ms = Date.now() - 31 * 60_000;
  core.transcripts.set(info.id, [
    { kind: "user_text", text: "Fix the pins", from: "person" },
    { kind: "assistant_text", text: "Done.\n\n## Ready to start\n1. Fix the baseline pin" },
  ]);
  const { task } = await openTask(core);
  await task.autoStartReady({ agent: "claude", account: null, model: null });
  expect([core.sent("orchestration.start").length, task.itemsStarted]).toEqual([0, null]);
});

it("offers no items from a numbered list that is not a report's Ready to start", async () => {
  const core = session({ state: "idle" });
  core.transcripts.set("s1", [
    { kind: "user_text", text: "Fix it", from: "person" },
    { kind: "assistant_text", text: "Done:\n\n1. Story order kept\n2. Bundle: moved\n3. Readiness test added" },
  ]);
  const { task } = await openTask(core);
  expect(task.items).toEqual([]);
});

it("sends a reply to an earlier passage with the passage quoted first, and keeps it off commands", async () => {
  const core = session({ state: "idle" });
  const { task, focusReply } = await openTask(core);
  await task.replyTo("  Run the full suite\n before verify?  ");
  expect(task.quote).toBe("Run the full suite before verify?");
  expect(focusReply).toHaveBeenCalledOnce();

  // A `/` command goes as typed; the quote waits for the next message.
  task.reply = "/compact";
  await task.send();
  await settle();
  task.reply = "yes, run it";
  await task.send();
  await settle();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual([
    "/compact",
    "> Run the full suite before verify?\n\nyes, run it",
  ]);
  expect(task.quote).toBeNull();

  // A queued reply edited again: its quote goes back above the box.
  core.status("s1", { state: "working" });
  await task.replyTo("Add the string");
  task.reply = "done";
  await task.send();
  await settle();
  expect(task.quote).toBeNull();
  await task.editQueued(task.current?.queue?.[0] ?? { id: 0, text: "" });
  expect(task.quote).toBe("Add the string");
  expect(task.reply).toBe("done");
});

it("sends the whole passage when the agent may no longer have it, and keeps it when a queued reply is edited", async () => {
  const core = session({ state: "idle" });
  const { task } = await openTask(core);
  const passage = `Plan:\n- move the store\n- ${"add the test ".repeat(30).trim()}`;
  await task.replyTo(passage, passage);
  expect(task.quote).toBe(clipQuote(passage));
  task.reply = "the first";
  await task.send();
  await settle();
  expect(core.sent("agents.send").map((c) => c.params.text)).toEqual([withQuote(null, "the first", passage)]);

  // Queued, then edited back into the box: it still goes in full.
  core.status("s1", { state: "working" });
  await task.replyTo(passage, passage);
  task.reply = "the second";
  await task.send();
  await settle();
  await task.editQueued(task.current?.queue?.[0] ?? { id: 0, text: "" });
  expect(task.quote).toBe(clipQuote(passage));
  await task.send();
  await settle();
  expect(core.sent("agents.queue").at(-1)?.params.text).toBe(withQuote(null, "the second", passage));
});

it("sends a reply that starts with a file's pill with the pill's mark, so it shows as a pill", async () => {
  const core = session({ state: "idle" });
  const { task } = await openTask(core);
  task.reply = " more.md and this one\n";
  await task.send();
  await settle();
  const sent = [...core.sent("agents.send"), ...core.sent("agents.resume")].map(
    (c) => (c.params as { text: string }).text,
  );
  expect(sent).toEqual([" more.md and this one"]);
});
