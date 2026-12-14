import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { reviewInbox } from "../inbox/reviews.svelte";
import { listCommands } from "../keys/commands";
import type { ReviewItem, Said } from "../lib/protocol";
import newsCases from "../lib/protocol/coordinator-news.json";
import { closeContextMenu, contextMenu, type MenuItem } from "../menu/context-menu.svelte";
import { Workspace } from "../shell/workspace.svelte";
import { handleOpenTerminalIn, type OpenIn } from "../terminal/open-in";
import { awayWatch } from "./away.svelte";
import { memoryPage } from "./memory/notes.svelte";
import { KEEP_PLAN } from "./memory/plan.svelte";
import { quickBox } from "./quick.svelte";
import { setupPage } from "./setup/team.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

afterEach(() => {
  if (app) unmount(app);
  app = null;
  awayWatch.reset();
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

function type(field: HTMLTextAreaElement | null | undefined, text: string): void {
  if (!field) throw new Error("no field");
  field.value = text;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
}

it("tells the Coordinator from the dock, which answers or starts a task; Mod+N over a task tells it without leaving", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // An opened project leaves the focus nowhere: the box takes it, so typing goes there.
  expect(document.activeElement?.id).toBe("coordinator-dock");
  // The page names itself; the top bar names the project.
  const title = target.querySelector("[data-testid=centre] h2");
  expect(title?.textContent?.trim()).toBe("Coordinator");
  expect(title?.classList.contains("visually-hidden")).toBe(false);

  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Add a health check endpoint");
  await settle();
  expect(core.sent("coordinator.send")[0]?.params.text).toBe("Add a health check endpoint");
  const lines = [...target.querySelectorAll("[data-entry]")].map((l) => l.textContent?.trim());
  // The person's line says whose it is to a screen reader; the log holds a real list.
  expect(lines[0]).toBe("You: Add a health check endpoint");
  expect(target.querySelector('[role="log"] > ol > li[data-entry]')).not.toBeNull();
  // The task hangs under the person's bubble as a hook, not as a line of its own (docs/specs/chat-style-a.md, 1):
  // its title opens it, its state is a glyph at the end, no sentence of Ovra's own leads it; a screen reader
  // hears "Started".
  expect(lines).toHaveLength(1);
  const hooks = target.querySelector("li[data-entry] + li[data-testid=coordinator-hooks]");
  expect(hooks?.querySelector("[data-testid=coordinator-task] .visually-hidden")?.textContent).toContain("Started");
  const line = hooks?.querySelector('[data-testid="coordinator-task"] button');
  expect(line?.textContent?.trim()).toBe("Add a health check endpoint");
  expect(line?.querySelector("[data-status]")).not.toBeNull();
  // The task started for the person's own line is its receipt, no news: nothing waits to be read.
  expect(core.sent("coordinator.read")).toHaveLength(0);

  // A quick question gets the Coordinator's own answer, a live "Thinking" until it comes.
  core.answers = "hold";
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Which branch are we on?");
  await settle();
  expect(target.querySelector('[data-testid="coordinator-thinking"]')?.textContent).toContain("Thinking");
  // Pulsing dots, as a working task shows, so a long answer never looks frozen.
  expect(target.querySelectorAll('[data-testid="coordinator-thinking"] .dots i')).toHaveLength(3);
  // The answer shows as it is written; under it, that it still works, since its last words can stay up
  // for minutes while it reads and runs (owner, 2026-12-09).
  core.emit({ type: "coordinator.partial", data: { project: "p1", reply_to: 3, text: "On **ma" } });
  await settle();
  expect(target.querySelector('[data-testid="coordinator-thinking"]')?.textContent).toContain("On");
  const turn = () => target.querySelector('[data-testid="coordinator-turn"]')?.textContent ?? "";
  expect(turn()).toContain("Working");
  // What it does, in a manager's words: never the command itself (owner, 2026-12-10).
  core.emit({
    type: "coordinator.partial",
    data: {
      project: "p1",
      reply_to: 3,
      text: "On **ma",
      doing: { name: "Bash", call: { kind: "execute", command: "git log -3" } },
    },
  });
  await settle();
  expect(turn()).toContain("Checking");
  expect(turn()).not.toContain("git log");
  // Its Stop is a control though the line is not read out.
  expect(target.querySelector('[data-testid="coordinator-stop"]')?.closest("[aria-hidden]")).toBeNull();
  // Stop is where the hand is, in the box in place of send, never beside the person's own line.
  expect(target.querySelector('[data-testid="coordinator-stop"]')?.closest("[data-testid=centre-dock]")).not.toBeNull();
  core.say("p1", { kind: "reply", reply_to: 3, text: "On **main**." });
  core.answers = "answer";
  await settle();
  expect(target.querySelector('[data-testid="coordinator-thinking"]')).toBeNull();
  expect(target.querySelector('[data-testid="coordinator-reply"] strong')?.textContent).toBe("main");

  // A report: one line per task with what came of it as a glyph; its outcome is read in the task.
  // What needs the person is left to the rows of what waits, at the end.
  const started = core.sessions[0]?.id ?? "";
  core.say("p1", {
    kind: "report",
    items: [
      { task: "t9", session: "gone", outcome: { state: "done", decided: "approved" }, text: "Wrote `notes.md`." },
      { task: "t1", session: started, outcome: { state: "approval" } },
    ],
  });
  await settle();
  const report = () => target.querySelector('[data-testid="coordinator-report"]');
  const rows = () =>
    [...(report()?.querySelectorAll('[data-testid="coordinator-task"]') ?? [])].map((r) =>
      r.textContent?.replace(/\s+/g, " ").trim(),
    );
  expect(rows()).toEqual(["the task , Kept"]);
  expect(report()?.textContent).not.toContain("notes.md");
  // One row per task: a later report about a task takes its row; a report left with none goes.
  core.say("p1", {
    kind: "report",
    items: [{ task: "t9", session: "gone", outcome: { state: "failed", message: "exit 1", retried: false } }],
  });
  await settle();
  expect(target.querySelectorAll('[data-testid="coordinator-report"]')).toHaveLength(1);
  expect(rows()).toEqual(["the task , Failed"]);

  // Asked to go on, it says what continued, and what could not and why.
  core.say("p1", {
    kind: "resumed",
    reply_to: 5,
    sessions: [started],
    not_resumed: [{ session: "gone", reason: "every agent place in this project is taken" }],
  });
  await settle();
  const resumed = target.querySelector('[data-testid="coordinator-resumed"]');
  expect(resumed?.textContent?.replace(/\s+/g, " ")).toContain("Continued Add a health check endpoint");
  expect(resumed?.textContent).toContain(": every agent place in this project is taken");
  core.say("p1", { kind: "resumed", reply_to: 5, sessions: [started, "gone"] });
  await settle();
  const several = target.querySelectorAll('[data-testid="coordinator-resumed"]')[1];
  // No sentence of Ovra's own over them: the lines say it.
  expect(several?.textContent).not.toContain("tasks:");
  expect(several?.querySelectorAll('[data-testid="coordinator-task"]')).toHaveLength(2);

  // Asked to archive a task (owner, 2026-12-10), it says so, and the task leaves the list once.
  core.say("p1", { kind: "closed", reply_to: 5, sessions: [started], archived: true });
  await settle();
  const closed = target.querySelector('[data-testid="coordinator-closed"]')?.textContent?.replace(/\s+/g, " ");
  expect(closed).toContain("Add a health check endpoint");
  expect(JSON.parse(localStorage.getItem("ovra.agents.closed.p1") ?? "[]")).toContain(started);
  expect(localStorage.getItem("ovra.coordinator.archived.p1")).not.toBeNull();

  // Answering tasks' questions in words: what it sent, and what waits for the person's own press.
  core.say("p1", {
    kind: "answered",
    reply_to: 5,
    answers: [{ task: "t1", session: started, question: "Keep the old flag?", answer: "Drop" }],
    left: [
      { task: "t1", session: started, question: "Delete the data?", answer: "only you answer this one, in its task" },
    ],
  });
  await settle();
  const answered = target.querySelector('[data-testid="coordinator-answered"]')?.textContent?.replace(/\s+/g, " ");
  // One "Answered for you" block (docs/specs/chat-style-a.md, 2): task, question, answer, and why.
  expect(answered).toContain("Answered for you");
  expect(answered).toContain("Add a health check endpoint: Keep the old flag? Drop your words");
  expect(answered).toContain("Left for you: Delete the data? only you answer this one, in its task");

  // A question the project's rules settle: the answer, the rule, and Change opens the task.
  core.say("p1", {
    kind: "decided",
    task: "t1",
    session: started,
    question: "Add serde (MIT)?",
    answer: "Yes",
    rule: "Add permissive dependencies without asking.",
  });
  await settle();
  // Right after the answered line: a row of the same block, not a line of its own.
  expect(target.querySelectorAll('[data-testid="coordinator-for-you"]')).toHaveLength(1);
  const decided = [...target.querySelectorAll('[data-testid="for-you-row"]')].at(-1);
  const words = decided?.textContent?.replace(/\s+/g, " ");
  expect(words).toContain(
    "Add a health check endpoint: Add serde (MIT)? Yes your rule: “Add permissive dependencies without asking.”",
  );
  workspace.openCoordinator();
  [...(decided?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Change")?.click();
  await settle();
  expect(workspace.selected).toBe(started);
  workspace.openCoordinator();
  await settle();

  // Over a task, Mod+N opens the box there; the task stays selected.
  const task = core.sessions[0]?.id ?? "";
  workspace.openTask(task);
  await settle();
  await listCommands()
    .find((c) => c.id === "agents.new_session")
    ?.run();
  await settle();
  const quick = target.querySelector<HTMLTextAreaElement>("#coordinator-quick");
  expect(document.activeElement).toBe(quick);
  type(quick, "Rename the flag");
  await settle();
  expect(workspace.selected).toBe(task);
  expect(target.querySelector('[role="status"]')?.textContent).toContain("Sent. The answer waits in the Coordinator.");
  expect(core.sent("orchestration.start")).toHaveLength(2);
  expect(quickBox.close()).toBe(true);

  // A draft stays with its project: another project's box starts empty, and the draft is back on return.
  workspace.openCoordinator();
  await settle();
  const dock = () => target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  const draft = dock();
  if (!draft) throw new Error("no dock");
  draft.value = "Half a thought";
  draft.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  workspace.project = { id: "p2", name: "other", root: "/other", last_opened_ms: null, trusted: false };
  await settle();
  expect(dock()?.value).toBe("");
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  await settle();
  expect(dock()?.value).toBe("Half a thought");
});

it("stops an answer being written; the box keeps the focus", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  core.answers = "hold";
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Which branch are we on?");
  await settle();
  target.querySelector<HTMLButtonElement>('[data-testid="coordinator-stop"]')?.click();
  await settle();
  expect(core.sent("coordinator.stop")[0]?.params).toEqual({ project: "p1" });
  expect(target.querySelector('[data-testid="coordinator-thinking"]')).toBeNull();
  expect(document.activeElement?.id).toBe("coordinator-dock");
});

it("names what the setup check found, and the API key warning until Got it", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.setupReport = {
    agents: [{ id: "claude", name: "Claude", setup: { ...core.setup, api_key_in_env: true } }],
    git: { state: "checked", found: { installed: false, version: null } },
    gh: { state: "skipped" },
    sandbox: { state: "unavailable", reason: "install bubblewrap (bwrap) to sandbox agents" },
    sandbox_switch: null,
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("[data-testid=coordinator-setup]")?.textContent).toContain("git is not installed");
  // The sandbox is off by default: no warning for it here.
  expect(target.querySelector("[data-testid=coordinator-setup]")?.textContent).not.toContain("sandbox");
  const key = target.querySelector("[data-testid=coordinator-api-key]");
  expect(key?.textContent).toContain("ANTHROPIC_API_KEY");
  key?.querySelector<HTMLButtonElement>("button")?.click();
  flushSync();
  expect(target.querySelector("[data-testid=coordinator-api-key]")).toBeNull();
  expect(localStorage.getItem("ovra.api-key-seen")).toBe("1");
});

it("says when the project's own Claude settings are off, and Check and trust opens the card", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.config = {
    fingerprint: "f1",
    items: [{ path: ".claude/settings.json", kind: "broad_allow_rules", entries: ["Bash(*)"] }],
  };
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const note = target.querySelector("[data-testid=coordinator-trust]");
  expect(note?.textContent).toBe("Project's Claude settings off (1 warning)");
  (note as HTMLButtonElement | null)?.click();
  await settle();
  expect(target.querySelector("[data-testid=coordinator-trust]")).toBeNull();
  expect(target.textContent).toContain("This project has its own Claude settings");
});

it("knows the open project's Claude account, and Use Work makes it every project's default", async () => {
  const core = new FakeAgentCore();
  const out = { ...core.setup, state: { state: "signed_out" as const } };
  core.accounts = [
    { account: { provider: "claude", id: "default", name: "Home", config_dir: null }, setup: out },
    {
      account: { provider: "claude", id: "work", name: "Work", config_dir: "/home/me/.claude-work" },
      setup: core.setup,
    },
  ];
  // The check above the conversation runs with the project's account, as the core's does.
  const report = (project: string | null) => {
    const own = (project && core.projectAccounts.get(project)) ?? core.defaultAccount ?? "default";
    return {
      agents: [{ id: "claude" as const, name: "Claude", setup: own === "work" ? core.setup : out }],
      git: { state: "checked" as const, found: { installed: true, version: "2.47.0" } },
      gh: { state: "skipped" as const },
      sandbox: { state: "available" as const, name: "bubblewrap", gaps: [], quiet: true },
      sandbox_switch: null,
    };
  };
  const call = core.call.bind(core);
  core.call = (async (request: Parameters<typeof call>[0]) => {
    if (request.method === "setup.check") core.setupReport = report(request.params.project ?? null);
    return call(request);
  }) as typeof core.call;
  core.projectAccounts.set("p1", "work");
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const note = () => target.querySelector(".new-box .note")?.textContent ?? "";
  const banner = () => target.querySelector("[data-testid=coordinator-account]")?.textContent ?? "";
  expect([note(), banner()]).toEqual(["", ""]);

  // Another project with no account of its own starts with Home: the box and the note above say so, not p1's Work.
  workspace.project = { id: "p2", name: "other", root: "/other", last_opened_ms: null, trusted: false };
  await settle();
  expect(core.sent("agents.accounts").map((c) => c.params.project)).toContain("p2");
  // The box says it once, with Sign in for Home as the way on and Work beside it; the note above stays quiet.
  expect(note()).toContain("Home is signed out.");
  expect([...target.querySelectorAll<HTMLButtonElement>(".new-box .note button")].map((b) => b.textContent)).toEqual([
    "Use Work",
    "Sign in",
  ]);
  expect([banner(), target.querySelector("[data-testid=coordinator-checks]")]).toEqual(["", null]);
  [...target.querySelectorAll<HTMLButtonElement>(".new-box .note button")]
    .find((b) => b.textContent === "Use Work")
    ?.click();
  await settle();
  // One choice for every project, and the note above checks again: both are gone.
  expect([note(), banner(), core.defaultAccount, core.projectAccounts.get("p2")]).toEqual(["", "", "work", undefined]);

  workspace.project = { id: "p3", name: "third", root: "/third", last_opened_ms: null, trusted: false };
  await settle();
  expect([note(), banner()]).toEqual(["", ""]);
});

it("shows the tasks' questions quietly under a footnote to the task; an option answers at once, Other answer takes words", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Triage TestFlight", { state: "working" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const ask = (id: string, text: string, extra: object = {}) => ({
    id,
    author: { kind: "coordinator" as const },
    body: { kind: "question" as const, to: { kind: "person" as const }, text, ...extra },
  });
  core.boards.set("t1", [
    ask("b1", "Blurry tab bar icons?", {
      options: ["SF Symbols", "Redraw"],
      recommended: 0,
      reason: "No files to wait for.",
      consequences: ["Sharp everywhere", "Needs the designer's files"],
      meanwhile: "Fixing spacing",
    }),
    ask("b2", "Dark screenshots too?", { options: ["Light only", "Both"], recommended: 0 }),
    ask("b3", "Anything else?"),
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const block = target.querySelector<HTMLElement>('[data-testid="coordinator-questions"]');
  const asks = () => [...(block?.querySelectorAll<HTMLElement>("[data-testid=coordinator-question]") ?? [])];
  // One footnote line for the task, then each question in a short sentence: never a tooltip over the conversation.
  expect(block?.querySelectorAll("[data-testid=coordinator-task]")).toHaveLength(1);
  expect(block?.querySelector("[data-testid=coordinator-task]")?.textContent).toContain("Triage TestFlight");
  expect(asks().map((q) => q.querySelector(".q")?.textContent)).toEqual([
    "Blurry tab bar icons?",
    "Dark screenshots too?",
    "Anything else?",
  ]);
  expect(asks().some((q) => q.querySelector("[title]"))).toBe(false);
  // Questions are not listed again among what else waits; no Send button: a press answers.
  expect(target.querySelector('[data-testid="coordinator-wait"]')).toBeNull();
  expect(block?.textContent).not.toContain("Send");
  // Options in one compact list: a letter, the option and its consequence, the suggested one ticked.
  const first = asks()[0]?.querySelectorAll<HTMLButtonElement>("[data-choice]") ?? [];
  expect([...first].map((c) => c.textContent?.replace(/\s+/g, " ").trim())).toEqual([
    "A SF Symbols Sharp everywhere Suggested",
    "B Redraw Needs the designer's files",
  ]);
  first[1]?.click();
  await settle();
  expect(core.sent("board.answer").map((c) => c.params)).toEqual([{ task: "t1", question: "b1", text: "Redraw" }]);

  // A question in words shows its field at once; Enter sends it, an empty field sends nothing.
  const words = block?.querySelector<HTMLTextAreaElement>("textarea.field");
  if (!words) throw new Error("no field");
  words.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("board.answer")).toHaveLength(1);
  words.value = "Ship it on Friday";
  words.dispatchEvent(new Event("input", { bubbles: true }));
  words.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  // Other answer swaps the options for a field with the focus; Escape brings the options back.
  block?.querySelector<HTMLButtonElement>("[data-testid=choices-other]")?.click();
  await settle();
  const own = block?.querySelector<HTMLTextAreaElement>("textarea.field");
  expect(document.activeElement).toBe(own);
  own?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  await settle();
  block?.querySelector<HTMLButtonElement>("[data-choice='0']")?.click();
  await settle();
  expect(core.sent("board.answer").map((c) => c.params.question)).toEqual(["b1", "b3", "b2"]);
  // Answered questions leave, and the block with them; what the person decided stays as a line each,
  // and the focus goes to the box, as nothing else waits.
  expect(target.querySelector('[data-testid="coordinator-questions"]')).toBeNull();
  await settle();
  expect(
    [...target.querySelectorAll('[data-testid="coordinator-answered-row"]')].map(
      (r) => `${r.querySelector(".q")?.textContent} ${r.querySelector(".a")?.textContent}`,
    ),
  ).toEqual(["Blurry tab bar icons? Redraw", "Anything else? Ship it on Friday", "Dark screenshots too? Light only"]);
  expect(document.activeElement?.closest("#coordinator-dock, [data-testid=coordinator-dock]")).not.toBeNull();
  // The bubble's context menu (Shift+F10 from the keyboard) offers the other options; picking one tells
  // the agent with a note, and the line goes.
  const bubble = target.querySelector<HTMLElement>('[data-testid="coordinator-answered-row"]');
  bubble?.focus();
  bubble?.dispatchEvent(new KeyboardEvent("keydown", { code: "F10", shiftKey: true, bubbles: true }));
  const items = contextMenu.open?.entries ?? [];
  expect(items.map((e) => (e === "separator" ? e : e.label))).toEqual(["Change to SF Symbols"]);
  const other = items[0];
  if (other && other !== "separator") await other.run();
  closeContextMenu(false);
  await settle();
  expect(core.sent("board.post").map((c) => c.params)).toEqual([
    { task: "t1", text: 'Changed my answer to b1 ("Blurry tab bar icons?"): SF Symbols' },
  ]);
  expect(target.querySelectorAll('[data-testid="coordinator-answered-row"]')).toHaveLength(2);
});

it("opens the task at the question from its footnote line", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Triage TestFlight", { state: "working" });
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
      at_ms: 5_000,
      author: { kind: "coordinator" },
      body: { kind: "question", to: { kind: "person" }, text: "Blurry tab bar icons?", options: ["Yes", "No"] },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target
    .querySelector<HTMLButtonElement>("[data-testid=coordinator-questions] [data-testid=coordinator-task] button")
    ?.click();
  expect(workspace.selected).toBe(lead.id);
  expect(workspace.openAt).toEqual({ session: lead.id, at_ms: 5_000 });
});

it("says what Ovra decided after 30 minutes in the Answered for you block where it decided; Change tells the agent", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Screenshots", { state: "working" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const ask = (id: string) => ({
    id,
    author: { kind: "coordinator" as const },
    body: {
      kind: "question" as const,
      to: { kind: "person" as const },
      text: `Dark too? ${id}`,
      options: ["Light", "Both"],
      recommended: 0,
    },
  });
  const took = (id: string, question: string) => ({
    id,
    author: { kind: "ovra" as const },
    body: {
      kind: "answer" as const,
      question,
      text: "Light. No answer from the person in 30 minutes…",
      taken: "waited" as const,
    },
    at_ms: Date.now(),
  });
  core.boards.set("t1", [ask("b1"), took("b2", "b1"), ask("b3"), took("b4", "b3")]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const block = () => target.querySelector<HTMLElement>('[data-testid="coordinator-for-you"]');
  const rows = () =>
    [...(block()?.querySelectorAll("li .row") ?? [])].map((r) => r.textContent?.replace(/\s+/g, " ").trim());
  expect(rows()).toEqual([
    "Screenshots: Dark too? b1 Light after 30 min Change",
    "Screenshots: Dark too? b3 Light after 30 min Change",
  ]);
  // In the conversation's lines, not gathered on the box.
  expect(block()?.closest(".talk")).not.toBeNull();
  expect(block()?.querySelector(".row .a")?.getAttribute("title")).toBe("Screenshots: Dark too? b1");
  expect(block()?.textContent).not.toContain("Got it");

  block()?.querySelector<HTMLButtonElement>("li .row button")?.click();
  await settle();
  const other = [...(block()?.querySelectorAll<HTMLButtonElement>(".others button") ?? [])];
  expect(other.map((b) => b.textContent)).toEqual(["Both"]);
  other[0]?.click();
  await settle();
  expect(core.sent("board.post").map((c) => c.params)).toEqual([
    { task: "t1", text: 'Changed my answer to b1 ("Dark too? b1"): Both' },
  ]);
  expect(rows()).toEqual(["Screenshots: Dark too? b3 Light after 30 min Change"]);
});

it("finds words in the Coordinator conversation with Mod+F and copies it as Markdown from More", async () => {
  const core = new FakeAgentCore();
  core.coordinator.set("p1", {
    entries: [
      { id: 1, at_ms: 1, kind: "you", text: "Which branch has the export fix?" },
      { id: 2, at_ms: 2, kind: "reply", reply_to: 1, text: "The **export** fix is on `main`." },
    ],
    read: 2,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  document.activeElement?.dispatchEvent(
    new KeyboardEvent("keydown", { key: "f", code: "KeyF", ctrlKey: true, bubbles: true }),
  );
  await settle();
  const field = target.querySelector<HTMLInputElement>("[data-testid=conversation-find] input");
  expect(document.activeElement).toBe(field);
  if (!field) return;
  field.value = "EXPORT";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  expect(target.querySelector("[data-testid=conversation-find-count]")?.textContent).toBe("1 of 2");

  const writeText = vi.fn(async () => {});
  vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
  try {
    target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
    flushSync();
    const copy = contextMenu.open?.entries.find(
      (e): e is MenuItem => !!e && e !== "separator" && e.label === "Copy as Markdown",
    );
    closeContextMenu();
    await copy?.run();
    await settle();
    expect(String(writeText.mock.calls[0]?.[0 as never])).toContain(
      "**You**\n\nWhich branch has the export fix?\n\n**Coordinator**\n\nThe **export** fix is on `main`.\n",
    );
  } finally {
    vi.unstubAllGlobals();
  }
});

it("edits the person's own line in place: Enter sends the new words, the line says edited", async () => {
  const core = new FakeAgentCore();
  core.coordinator.set("p1", {
    entries: [
      { id: 1, at_ms: 1, kind: "you", text: "Which branch?" },
      { id: 2, at_ms: 2, kind: "reply", reply_to: 1, text: "main" },
      // The Coordinator's answer to an edit hangs off a line the page does not draw.
      { id: 3, at_ms: 3, kind: "edited", to: 1 },
    ],
    read: 3,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelectorAll("[data-entry]").length).toBe(2);
  // Only the person's line has Edit.
  expect(target.querySelectorAll("[data-testid=edit-message]").length).toBe(1);
  target.querySelector<HTMLButtonElement>("[data-entry='1'] [data-testid=edit-message]")?.click();
  flushSync();
  const field = target.querySelector<HTMLTextAreaElement>("[data-testid=edit-field]");
  expect(field?.value).toBe("Which branch?");
  expect(document.activeElement).toBe(field);
  type(field, "Which tag?");
  await settle();
  expect(core.sent("coordinator.edit")[0]?.params).toEqual({ project: "p1", id: 1, text: "Which tag?" });
  const line = target.querySelector("[data-entry='1']");
  expect(line?.textContent).toContain("Which tag?");
  expect(line?.querySelector("[data-testid=sent-at]")?.getAttribute("data-ago")).toContain("· edited");
});

it("starts the conversation over from More at once: Undo or Show earlier brings the lines back", async () => {
  const core = new FakeAgentCore();
  core.coordinator.set("p1", {
    entries: [
      { id: 1, at_ms: 1, kind: "you", text: "Which branch?" },
      { id: 2, at_ms: 2, kind: "reply", reply_to: 1, text: "On `main`." },
    ],
    read: 2,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const item = () => {
    target.querySelector<HTMLButtonElement>("[data-testid=coordinator-more]")?.click();
    flushSync();
    const found = contextMenu.open?.entries.find(
      (e): e is MenuItem => !!e && e !== "separator" && e.label === "New conversation",
    );
    closeContextMenu();
    return found;
  };
  const lines = () => target.querySelectorAll("[data-entry]").length;
  const button = (text: string) =>
    [...target.querySelectorAll<HTMLButtonElement>("[data-testid=coordinator-fresh] button")].find(
      (b) => b.textContent === text,
    );
  await item()?.run();
  await settle();
  expect(core.sent("coordinator.start_over")).toHaveLength(1);
  expect(lines()).toBe(0);
  // Nothing new to start over from.
  expect(item()?.disabled).toBe(true);
  button("Undo")?.click();
  await settle();
  expect(core.sent("coordinator.undo_start_over")[0]?.params).toEqual({ project: "p1", id: 3 });
  expect([lines(), button("Show earlier conversation")]).toEqual([2, undefined]);

  // Started over again, the earlier lines show above a divider when asked.
  await item()?.run();
  await settle();
  button("Show earlier conversation")?.click();
  flushSync();
  expect(lines()).toBe(3);
  expect(target.querySelector("[data-testid=coordinator-divider]")?.textContent?.trim()).toBe("New conversation");
});

it("opens a long conversation at a screen of lines, draws the rest of its last 60 after each frame, and older ones on request", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
  // jsdom lays nothing out: the conversation is taller than the page.
  const tall = vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockReturnValue(20000);
  const box = vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockReturnValue(800);
  try {
    const core = new FakeAgentCore();
    // The person's lines: plain text draws fastest, and the test is about how many are drawn.
    const entries = Array.from({ length: 64 }, (_, i) => ({
      id: i + 1,
      at_ms: i + 1,
      kind: "you" as const,
      text: `Line ${i + 1}`,
    }));
    core.coordinator.set("p1", { entries, read: 64 });
    const workspace = new Workspace();
    workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    app = mount(TestHost, { target, props: { transport: core, workspace } });
    await settle();
    const drawn = () => [...target.querySelectorAll<HTMLElement>("[data-entry]")].map((l) => Number(l.dataset.entry));
    const earlier = () => target.querySelector<HTMLButtonElement>("[data-testid=coordinator-show-earlier]");
    expect(drawn()).toHaveLength(15);
    expect(drawn()[0]).toBe(50);
    vi.advanceTimersByTime(300);
    await settle();
    expect(drawn()).toHaveLength(60);
    expect(drawn()[0]).toBe(5);
    earlier()?.click();
    await settle();
    expect(drawn()).toHaveLength(64);
    expect(earlier()).toBeNull();
  } finally {
    tall.mockRestore();
    box.mockRestore();
    vi.useRealTimers();
  }
});

it("answers a line above New conversation with the whole passage, as the Coordinator no longer has it", async () => {
  const core = new FakeAgentCore();
  const old = `The export fix is on main.\n\n- ${"tests pass ".repeat(30).trim()}`;
  core.coordinator.set("p1", {
    entries: [
      { id: 1, at_ms: 1, kind: "you", text: "Which branch?" },
      { id: 2, at_ms: 2, kind: "reply", reply_to: 1, text: old },
      { id: 3, at_ms: 3, kind: "fresh" },
      { id: 4, at_ms: 4, kind: "you", text: "And now?" },
      { id: 5, at_ms: 5, kind: "reply", reply_to: 4, text: "Still on main." },
    ],
    read: 5,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  [...target.querySelectorAll<HTMLButtonElement>("[data-testid=coordinator-fresh] button")]
    .find((b) => b.textContent === "Show earlier conversation")
    ?.click();
  flushSync();
  const replies = () =>
    target.querySelectorAll<HTMLButtonElement>("[data-testid=coordinator-reply] [data-testid=reply-message]");
  replies()[0]?.click();
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Merge it");
  await settle();
  replies()[1]?.click();
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Good");
  await settle();
  const sent = core.sent("coordinator.send").map((c) => String(c.params.text));
  expect(sent[0]).toBe(`> The export fix is on main.\n>\n> - ${"tests pass ".repeat(30).trim()}\n\nMerge it`);
  expect(sent[1]).toBe("> Still on main.\n\nGood");
});

it("offers another Claude account on this computer when this project's is signed out", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const signedOut = { ...core.setup, state: { state: "signed_out" as const } };
  core.setupReport = {
    agents: [{ id: "claude", name: "Claude", setup: signedOut }],
    git: { state: "checked", found: { installed: true, version: "2.47.0" } },
    gh: { state: "skipped" },
    sandbox: { state: "available", name: "bubblewrap", gaps: [], quiet: true },
    sandbox_switch: null,
  };
  core.accounts = [
    { account: { provider: "claude", id: "default", name: "Default", config_dir: null }, setup: signedOut },
  ];
  core.found = ["/Users/me/.claude-work"];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("[data-testid=coordinator-setup]")).toBeNull();
  const note = target.querySelector("[data-testid=coordinator-account]");
  expect(note?.textContent).toContain("Another Claude account is in /Users/me/.claude-work.");
  const use = note?.querySelector<HTMLButtonElement>("button");
  expect(use?.textContent).toBe("Use Work");

  use?.click();
  await settle();
  expect(core.sent("agents.save_account")[0]?.params.account).toMatchObject({
    name: "Work",
    config_dir: "/Users/me/.claude-work",
  });
  expect(core.sent("agents.set_default_account")[0]?.params).toEqual({ account: "account-1" });
});

it("keeps what waits where it began to wait, so the conversation stays in the order it was said", async () => {
  const core = new FakeAgentCore();
  core.addSession("p1", "Broken build", { state: "failed", message: "exit 1" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const talk = () =>
    [...target.querySelectorAll<HTMLElement>(".talk > li")]
      .slice(1)
      .map((li) => (li.classList.contains("you") ? "you" : li.classList.contains("waits") ? "waits" : "said"));
  // What waits is a card where it began to wait; the person's later lines go under it, in the order said.
  expect(target.querySelector(".talk [data-testid=coordinator-waits]")).not.toBeNull();
  expect(target.querySelector("[data-testid=centre-dock] [data-testid=coordinator-waits]")).toBeNull();
  expect(talk()).toEqual(["waits"]);
  // Out of sight (no layout here: never in the frame), one slim line over the box brings it into view and focus.
  const line = target.querySelector<HTMLButtonElement>("[data-testid=coordinator-wait-line]");
  expect(line?.textContent?.trim()).toBe("1 waiting");
  line?.click();
  await settle();
  expect(target.querySelector(".talk [data-testid=coordinator-waits]")?.contains(document.activeElement)).toBe(true);
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Fix the build");
  await settle();
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "these");
  await settle();
  // The conversation only grows at its end, in the order things were said: the card stays where it was.
  expect(talk()).toEqual(["waits", "you", "said", "you", "said"]);
});

it("says how much the Coordinator decides alone, and set to ask first starts a task on the person's Start", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // Balanced, the header says nothing of it.
  const word = () => target.querySelector<HTMLButtonElement>("[data-testid=coordinator-decides-word]");
  expect(word()).toBeNull();
  expect(target.querySelector("[data-testid=coordinator-decides]")).toBeNull();
  setupPage.open = true;
  await settle();
  const positions = () => [
    ...target.querySelectorAll<HTMLButtonElement>("[data-testid=coordinator-decides] [role=radio]"),
  ];
  expect(positions().map((b) => [b.textContent, b.getAttribute("aria-checked")])).toEqual([
    ["Asks me", "false"],
    ["Balanced", "true"],
    ["On its own", "false"],
  ]);
  // Its tooltip says what it means.
  expect(positions()[2]?.title).toContain("keeps checked work");
  // One stop in the tab order, arrow keys move the pick.
  expect(positions().map((b) => b.tabIndex)).toEqual([-1, 0, -1]);
  positions()[1]?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowRight", bubbles: true }));
  await settle();
  expect(core.sent("coordinator.set_decides")[0]?.params).toEqual({ project: "p1", decides: "alone" });
  positions()[0]?.click();
  await settle();
  expect(core.sent("coordinator.set_decides")[1]?.params).toEqual({ project: "p1", decides: "asks" });
  expect(positions()[0]?.getAttribute("aria-checked")).toBe("true");
  target.querySelector<HTMLButtonElement>("[data-testid=setup-back]")?.click();
  await settle();
  // Not Balanced: one quiet word in the header, which opens the setup again.
  expect(word()?.textContent?.trim()).toBe("Asks me");

  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Add a health check endpoint");
  await settle();
  expect(core.sent("orchestration.start")).toHaveLength(0);
  // It waits above the box with the person's words, Start and Not now.
  const proposal = () => target.querySelector("[data-testid=coordinator-proposal]");
  const button = (name: string) =>
    [...(proposal()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === name);
  expect(proposal()?.textContent).toContain("“Add a health check endpoint”");
  // No fixed sentence over it: the tray is what waits.
  expect(target.querySelector("[data-testid=coordinator-waits]")?.textContent).not.toContain("wait for you");
  button("Start")?.click();
  await settle();
  expect(core.sent("coordinator.start")[0]?.params).toEqual({ project: "p1", reply_to: 1 });
  expect(core.sent("orchestration.start")).toHaveLength(1);
  // Started, it is no longer offered.
  expect(proposal()).toBeNull();

  // Not now: it waits no more, and the line it leaves still starts it.
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Add a status page");
  await settle();
  button("Not now")?.click();
  await settle();
  expect(core.sent("coordinator.not_now")[0]?.params).toMatchObject({ project: "p1" });
  expect(proposal()).toBeNull();
  const line = target.querySelector("[data-testid=coordinator-not-now]");
  // Only the way back: no sentence of Ovra's own.
  expect(line?.textContent?.trim()).toBe("Coordinator Start");
  line?.querySelector("button")?.click();
  await settle();
  expect(core.sent("coordinator.start")).toHaveLength(2);
});

it("says the sites the person allowed, and Undo takes them out of the network list and tells the task", async () => {
  vi.setSystemTime(10_000_000);
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Sign in with Apple", { state: "working" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.sites.set("p1", [{ host: "docs.rs" }, { host: "appleid.apple.com" }]);
  core.boards.set("t1", [
    {
      id: "b1",
      author: { kind: "worker", name: "apple-server" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "Allow the site?",
        settings: [{ key: "site", site: { host: "appleid.apple.com" } }],
      },
    },
    {
      id: "b2",
      author: { kind: "person" },
      body: { kind: "answer", question: "b1", text: "Applied: Network: allow appleid.apple.com." },
      at_ms: Date.now(),
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const row = target.querySelector('[data-testid="coordinator-answered-row"]');
  expect(row?.textContent?.replace(/\s+/g, " ").trim()).toBe("Allowed appleid.apple.com Undo");
  row?.querySelector<HTMLButtonElement>("button")?.click();
  await settle();
  expect(core.sites.get("p1")).toEqual([{ host: "docs.rs" }]);
  expect(core.sent("board.post").map((c) => c.params.text)).toEqual([
    "Undid my answer to b1: appleid.apple.com no longer allowed.",
  ]);
  expect(target.querySelector('[data-testid="coordinator-answered-row"]')).toBeNull();
});

it("says why an agent asks for a setting under the row that names the change", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Merge the branch", { state: "working" });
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
        text: "The merge cannot write its git folder.",
        settings: [{ key: "task_access", level: "work_alone" }],
      },
    },
  ]);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // The first question is open at once.
  expect(target.querySelector('[data-testid="settings-why"]')?.textContent).toBe(
    "The merge cannot write its git folder.",
  );
});

it("keeps what the person answered as a quiet line after the line that was last then", async () => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "Date"] });
  try {
    const core = new FakeAgentCore();
    const lead = core.addSession("p1", "Sign in with Apple", { state: "working" });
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
        author: { kind: "worker", name: "apple-server" },
        body: { kind: "question", to: { kind: "person" }, text: "Which one?", options: ["Web", "Phone"] },
      },
      {
        id: "b2",
        author: { kind: "person" },
        body: { kind: "answer", question: "b1", text: "Web" },
        at_ms: Date.now(),
      },
    ]);
    const workspace = new Workspace();
    workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    app = mount(TestHost, { target, props: { transport: core, workspace } });
    await settle();
    const row = () => target.querySelector('[data-testid="coordinator-answered-row"]');
    expect(row()?.textContent?.replace(/\s+/g, " ").trim()).toBe("You answered Which one? Web");
    expect(row()?.closest(".talk > li.quiet")).not.toBeNull();
    // Change is in its context menu, so nothing shows or moves under the pointer.
    row()?.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX: 5, clientY: 5 }));
    expect(contextMenu.open?.entries.map((e) => (e === "separator" ? e : e.label))).toEqual(["Change to Phone"]);
    closeContextMenu(false);
    // It stays: nothing fades under the person's eyes.
    vi.advanceTimersByTime(60_000);
    await settle();
    expect(row()).not.toBeNull();
  } finally {
    vi.useRealTimers();
  }
});

it("says when it kept a task's work itself, its check passed, with Undo", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Fix the login", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  core.reviews = [
    {
      id: "r1",
      project: "p1",
      session: lead.id,
      state: "approved",
      auto_kept: true,
      can_undo_keep: true,
      not_copied: [],
      files: [{ path: "a.rs", by: "agent" }],
      git_changes: [],
    } as unknown as ReviewItem,
  ];
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  void reviewInbox(core).show("p1");
  await settle();
  core.say("p1", { kind: "started", reply_to: 1, task: "t1", session: lead.id });
  core.say("p1", {
    kind: "report",
    items: [{ task: "t1", session: lead.id, outcome: { state: "done", decided: "approved" }, kept: ["a.rs"] }],
  });
  await settle();
  // Right under its Started line the report adds only what the task put into the project, not its title again.
  expect(target.querySelectorAll('[data-testid="coordinator-task"]')).toHaveLength(1);
  // Kept by itself: a mark whose words only a tooltip and a screen reader have, and Undo.
  const line = target.querySelector('[data-testid="report-decided"]');
  expect(line?.textContent?.replace(/\s+/g, " ").trim()).toBe("Kept, its check passed Undo");
  expect(line?.querySelector(".mark")?.getAttribute("title")).toBe("Kept, its check passed");
  line?.querySelector("button")?.click();
  await settle();
  expect(core.sent("review.undo_keep").map((c) => c.params)).toEqual([{ id: "r1" }]);
});

it("hangs a task under the Coordinator's retelling, never the lead's whole report, and opens the task at it", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Redmine for me", { state: "idle" });
  core.tasks.push({
    id: "t1",
    project: "p1",
    coordinator: lead.id,
    workers: [],
    limits: { max_workers: 3, budget_micro_usd: null },
    spent_micro_usd: 0,
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  core.say("p1", { kind: "started", reply_to: 1, task: "t1", session: lead.id });
  const answer = "Three issues are yours.\n\n## What changed\n\n- #41 Login fails\n- #42 Typo";
  const report = core.say("p1", {
    kind: "report",
    items: [{ task: "t1", session: lead.id, outcome: { state: "done" }, text: "Three issues are yours.", answer }],
  });
  core.say("p1", { kind: "reply", reply_to: 1, text: "Three issues are yours: the login one first." });
  await settle();
  expect(target.textContent).not.toContain("#41 Login fails");
  // The retelling, then the task's line hung under it: the report's place above it is empty.
  const said = [...target.querySelectorAll("[data-entry]")].map((el) => el.getAttribute("data-testid"));
  expect(said.slice(-2)).toEqual(["coordinator-reply", "coordinator-report"]);
  const foot = target.querySelector('[data-testid="coordinator-report"]');
  expect(foot?.classList.contains("line")).toBe(true);
  foot?.querySelector<HTMLButtonElement>('[data-testid="coordinator-task"] button')?.click();
  expect(workspace.selected).toBe(lead.id);
  expect(workspace.openAt).toEqual({ session: lead.id, at_ms: report.at_ms });
});

it("hangs a line under the Coordinator's words for a task they name whose report shows no line, opening that report", async () => {
  const core = new FakeAgentCore();
  const lead = core.addSession("p1", "Update the libraries", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // Waits for the person: its report draws no line of its own (the rows of what waits show it).
  const report = core.say("p1", {
    kind: "report",
    items: [{ task: "t1", session: lead.id, outcome: { state: "review" }, text: "Firebase 4, Gradle 9." }],
  });
  core.say("p1", { kind: "reply", reply_to: 1, text: "«Update the libraries» is done and merged." });
  await settle();
  const said = [...target.querySelectorAll("li.said")].map((el) => el.getAttribute("data-testid"));
  expect(said.slice(-2)).toEqual(["coordinator-reply", "coordinator-named"]);
  const foot = target.querySelector('[data-testid="coordinator-named"]');
  expect(foot?.classList.contains("line")).toBe(true);
  foot?.querySelector<HTMLButtonElement>('[data-testid="coordinator-task"] button')?.click();
  expect(workspace.selected).toBe(lead.id);
  expect(workspace.openAt).toEqual({ session: lead.id, at_ms: report.at_ms });
});

it("says what came while the person was away from Ovra itself, from when they last read the conversation", async () => {
  const core = new FakeAgentCore();
  const now = Date.now();
  core.readAt.set("p1", now - 9 * 3_600_000);
  core.coordinator.set("p1", {
    read: 0,
    entries: [
      { id: 1, at_ms: now - 10 * 3_600_000, kind: "you", text: "Fix the login" },
      {
        id: 2,
        at_ms: now - 3_600_000,
        kind: "report",
        items: [
          {
            task: "t9",
            session: "gone",
            outcome: { state: "done", decided: "approved" },
            text: "Login fixed. Tests pass.",
          },
          { task: "t8", session: "asks", outcome: { state: "question" }, text: "Which one?" },
        ],
      },
      // The same task asking again: counted once, and only in the rows of what waits.
      {
        id: 3,
        at_ms: now - 1_800_000,
        kind: "report",
        items: [{ task: "t8", session: "asks", outcome: { state: "question" } }],
      },
    ],
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  // In the conversation where the person came back, not pinned with what waits.
  const line = target.querySelector("[data-testid=coordinator-away-line]");
  expect(line?.textContent).toContain("While you were away · 9 h");
  expect(line?.textContent).not.toContain("need");
  expect(target.querySelector("[data-testid=coordinator-waits]")?.textContent ?? "").not.toContain(
    "While you were away",
  );
  // Each task done meanwhile by its line, where the person left; no agent's sentence out of place.
  expect(target.querySelector("[data-testid=coordinator-away]")?.textContent).not.toContain("Login fixed.");
  // Above what came meanwhile, under "New": the Coordinator's own words follow it in place.
  const lines = [
    ...target.querySelectorAll("[data-testid=new-divider], [data-testid=coordinator-away-line], [data-entry]"),
  ];
  expect(lines.map((l) => l.getAttribute("data-testid") ?? l.getAttribute("data-entry")).slice(0, 3)).toEqual([
    "1",
    "new-divider",
    "coordinator-away-line",
  ]);
});

it("takes no time the person spent in this window, on other pages, for a break", async () => {
  const core = new FakeAgentCore();
  // Read an hour ago, but Ovra's window was open since: they were here.
  core.readAt.set("p1", Date.now() - 3_600_000);
  awayWatch.openedAt = Date.now() - 2 * 3_600_000;
  core.coordinator.set("p1", {
    read: 0,
    entries: [
      {
        id: 1,
        at_ms: Date.now() - 1_800_000,
        kind: "report",
        items: [{ task: "t9", session: "s9", outcome: { state: "done" }, text: "Loader fixed." }],
      },
    ],
  });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("[data-testid=coordinator-away-line]")).toBeNull();
  expect(target.querySelector("[data-testid=coordinator-report]")).not.toBeNull();
});

it("keeps one project's away line and its reports out of another project's conversation", async () => {
  const core = new FakeAgentCore();
  const now = Date.now();
  core.readAt.set("p1", now - 9 * 3_600_000);
  core.coordinator.set("p1", {
    read: 0,
    entries: [
      {
        id: 1,
        at_ms: now - 3_600_000,
        kind: "report",
        items: [{ task: "t9", session: "s9", outcome: { state: "done" }, text: "Loader fixed." }],
      },
    ],
  });
  core.coordinator.set("p2", { read: 0, entries: [{ id: 1, at_ms: now, kind: "you", text: "Make slides" }] });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "ios", root: "/ios", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  expect(target.querySelector("[data-testid=coordinator-away] li")).not.toBeNull();
  workspace.project = { id: "p2", name: "slides", root: "/slides", last_opened_ms: null, trusted: true };
  await settle();
  expect(target.textContent).toContain("Make slides");
  expect(target.querySelector("[data-testid=coordinator-away-line]")).toBeNull();
  expect(target.querySelector("[data-testid=coordinator-report]")).toBeNull();
  // Back in its own project, the line is where it was.
  workspace.project = { id: "p1", name: "ios", root: "/ios", last_opened_ms: null, trusted: true };
  await settle();
  expect(target.querySelector("[data-testid=coordinator-away] li")).not.toBeNull();
});

it("notices a break taken on another page, and says each task once there: Failed and why", async () => {
  const core = new FakeAgentCore();
  const now = Date.now();
  const failed = { state: "failed", message: "API Error: 529 Overloaded", retried: false } as const;
  core.coordinator.set("p1", {
    read: 0,
    entries: [
      { id: 1, at_ms: now - 50 * 60_000, kind: "you", text: "Fix the build" },
      { id: 2, at_ms: now - 30 * 60_000, kind: "report", items: [{ task: "t1", session: "s1", outcome: failed }] },
      // Settled after the person came back, while they worked on another page: said in place, not in the pile.
      {
        id: 3,
        at_ms: now - 60_000,
        kind: "report",
        items: [{ task: "t2", session: "s2", outcome: { state: "done" } }],
      },
    ],
  });
  // The window was hidden on a task page 40 minutes ago, back 5 minutes ago; the Coordinator page was not there.
  awayWatch.visibility(true, now - 45 * 60_000);
  awayWatch.visibility(false, now - 5 * 60_000);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const block = target.querySelector("[data-testid=coordinator-away-line]");
  expect(block?.textContent).toContain("While you were away · 40 min");
  expect(block?.textContent).toContain("Failed");
  expect(block?.textContent).toContain("Claude's servers are busy right now.");
  // The report written meanwhile is not said again; the one after the person came back stays where it came.
  const reports = target.querySelectorAll("[data-testid=coordinator-report]");
  expect([...reports].map((r) => r.getAttribute("data-entry"))).toEqual(["3"]);
  expect(block?.querySelectorAll("[data-testid=coordinator-away] > li")).toHaveLength(1);
  // One next step in the block itself: the failed task opens.
  const next = block?.querySelector<HTMLButtonElement>("[data-testid=coordinator-away-next]");
  expect(next?.textContent).toBe("Open the failed task");
  next?.click();
  expect(workspace.selected).toBe("s1");
});

it("says each change of the plan in the conversation, and Change opens the plan", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  core.say("p1", { kind: "planned", text: "Added the stop “Login”" });
  await settle();
  const line = target.querySelector("[data-testid=coordinator-planned]");
  expect(line?.textContent).toContain("Plan: Added the stop “Login”");
  line?.querySelector("button")?.click();
  expect(memoryPage.open).toBe(true);
  expect(memoryPage.view).toBe("plan");
  memoryPage.open = false;
});

it("runs ! in the Coordinator's box as a command in the project's folder, shows its output and sends it with the next message", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  if (!field) throw new Error("no field");
  field.value = "! ls";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  await settle();
  // The box turns into a command line before Enter: a "Command" line, Run instead of Start, no "+" or task chips.
  const box = field.closest("form");
  expect(box?.classList.contains("command")).toBe(true);
  expect(box?.querySelector("[data-testid=command-chip] b")?.textContent).toBe("Command");
  expect(box?.querySelector('[aria-label="Add context"]')).toBeNull();
  expect(box?.querySelector("[type=submit]")?.getAttribute("aria-label")).toBe("Run");
  // The field drops the `!`: the mode says it.
  expect(field.value).toBe("ls");
  expect(box?.querySelector('[aria-label="How this task runs"]')).toBeNull();
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("shell.run").map((c) => c.params)).toEqual([{ project: "p1", command: "ls" }]);
  expect(core.sent("coordinator.send")).toEqual([]);
  expect(field.value).toBe("");
  core.finishRun(1, { kind: "exited", code: 0 }, ["README.md", "src"]);
  await settle();
  const run = target.querySelector("[data-testid=command-run]");
  expect(run?.querySelector(".command")?.textContent).toContain("ls");
  expect(run?.querySelector("pre")?.textContent).toBe("README.md\nsrc");
  expect(run?.textContent).toContain("Goes to the Coordinator with your next message");

  // Up brings the last command back.
  field.value = "!";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowUp", bubbles: true }));
  await settle();
  expect(field.value).toBe("ls");

  // Emptied, Backspace leaves command mode, which came with the `!`.
  field.value = "";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Backspace", bubbles: true }));
  await settle();
  expect(field.closest("form")?.classList.contains("command")).toBe(false);
  type(field, "What is in it?");
  await settle();
  expect(core.sent("coordinator.send")[0]?.params.text).toBe("What is in it?");
  // The block stays where it ran, and says the output went.
  expect(target.querySelector("[data-testid=command-run]")?.textContent).toContain(
    "Went to the Coordinator with your message",
  );
});

it("asks once about a task still working after the check-in hours, with Stop while it works", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  const lead = core.addSession("p1", "Slow refactor", { state: "working" });
  await settle();
  core.say("p1", { kind: "check_in", task: "t1", session: lead.id, hours: 2 });
  await settle();
  const line = target.querySelector("[data-testid=coordinator-check-in]");
  expect(line?.textContent).toMatch(/Still working: Slow refactor\s+2 h/);
  line?.querySelector("button")?.click();
  await settle();
  expect(core.sent("orchestration.stop")[0]?.params).toEqual({ task: "t1" });
  // Once it ended, the line no longer offers Stop.
  core.status(lead.id, { state: "stopped" });
  await settle();
  expect(target.querySelector("[data-testid=coordinator-check-in] button")).toBeNull();
});

it("shows setup changes said in words as one card the person applies once", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const card = core.say("p1", {
    kind: "settings",
    reply_to: 1,
    changes: [{ key: "pace", pace: "max" }, { key: "quiet", quiet: { from: "22:00", to: "08:00" } }, { key: "parts" }],
  });
  await settle();
  const shown = () => target.querySelector("[data-testid=coordinator-settings]");
  expect([...(shown()?.querySelectorAll("li") ?? [])].map((l) => l.textContent)).toEqual([
    "Speed: Fast",
    "Quiet hours: 22:00–08:00",
    "Does the work: Claude",
  ]);
  shown()?.querySelector("button")?.click();
  await settle();
  expect(core.sent("coordinator.apply_settings")[0]?.params).toMatchObject({ project: "p1", id: card.id });
  expect(shown()?.querySelector("button")).toBeNull();
  expect(shown()?.querySelector("[data-testid=settings-applied] .mark")?.getAttribute("title")).toBe("Applied");
});

it("says each finished step with the task's name, and the digest of what settled quietly", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  const lead = core.addSession("p1", "Export", { state: "working" });
  await settle();
  core.say("p1", { kind: "step", task: "t1", session: lead.id, step: "Add the button", done: 1, of: 3 });
  core.say("p1", { kind: "digest", settled: 3, waiting: 1 });
  await settle();
  expect(target.querySelector("[data-testid=coordinator-step]")?.textContent).toContain("Export: Add the button 1/3");
  expect(target.querySelector("[data-testid=coordinator-digest]")?.textContent?.replace(/\s+/g, " ")).toContain(
    "Tasks settled: 3 Wait for you: 1",
  );
});

it("offers only the latest next steps as buttons that send the step as the person's message, gone once they write", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  core.say("p1", { kind: "reply", reply_to: 1, text: "Two files: [slides.md](slides.md)." });
  core.say("p1", { kind: "next", reply_to: 1, steps: ["Open the slides", "Make a real deck"] });
  await settle();
  const next = () => target.querySelector("[data-testid=coordinator-next]");
  const buttons = [...(next()?.querySelectorAll("button") ?? [])];
  expect(buttons.map((b) => b.textContent)).toEqual(["Open the slides", "Make a real deck"]);
  core.say("p1", { kind: "next", reply_to: 1, steps: ["Push it", "Make a real deck"] });
  await settle();
  const all = target.querySelectorAll("[data-testid=coordinator-next]");
  expect([...all].map((n) => [...n.querySelectorAll("button")].map((b) => b.textContent))).toEqual([
    ["Push it", "Make a real deck"],
  ]);
  [...(next()?.querySelectorAll("button") ?? [])][1]?.click();
  await settle();
  expect(core.sent("coordinator.send")[0]?.params).toMatchObject({ project: "p1", text: "Make a real deck" });
  core.say("p1", { kind: "you", text: "Make a real deck" });
  await settle();
  expect(next()).toBeNull();
});

it("a lesson is kept at once, with Discard and Undo where it was said", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  core.remember("p1", "Slides mean a deck", 1, "lesson");
  core.say("p1", { kind: "reply", reply_to: 1, text: "Sorry, I will make a deck." });
  await settle();
  const line = () => target.querySelector("[data-testid=coordinator-remembered]");
  expect(line()?.textContent).toContain("Lesson: “Slides mean a deck”");
  const discard = line()?.querySelector("button");
  expect(discard?.textContent).toBe("Discard");
  discard?.click();
  await settle();
  expect(core.notes.get("p1")).toEqual([]);
  expect(line()?.textContent).toContain("Discarded “Slides mean a deck”.");
});

it("a stopped command offers to put it in the side's Terminal, typed for the person's Enter, in the same folder", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  const opened: [string, OpenIn | undefined][] = [];
  const stop = handleOpenTerminalIn((cwd, more) => void opened.push([cwd, more]));
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const field = target.querySelector<HTMLTextAreaElement>("#coordinator-dock");
  type(field, "!npm init");
  await settle();
  core.finishRun(1, { kind: "stopped" });
  await settle();
  const button = [...target.querySelectorAll<HTMLButtonElement>("[data-testid=command-run] .foot button")].find(
    (b) => b.textContent?.trim() === "Put in Terminal",
  );
  button?.click();
  await settle();
  stop();
  expect(workspace.side).toMatchObject({ open: true, tab: "terminal" });
  expect(opened).toEqual([["", { type: "npm init" }]]);
});

it("leaves the person reading up while the Coordinator's lines come, and their own line brings the end back", async () => {
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "What is left?");
  await settle();
  const body = target.querySelector<HTMLElement>("[data-testid=centre-body]");
  if (!body) throw new Error("no body");
  // jsdom lays nothing out: give the body a height. It scrolls from its end (kit/end-box.ts): 0 there,
  // negative above it.
  Object.defineProperty(body, "scrollHeight", { value: 1000 });
  Object.defineProperty(body, "clientHeight", { value: 200 });
  expect(body.style.flexDirection).toBe("column-reverse");
  body.scrollTop = -20;
  body.dispatchEvent(new Event("scroll"));
  core.say("p1", { kind: "reply", reply_to: 1, text: "One more thing." });
  await settle();
  expect(body.scrollTop).toBe(-20);
  type(target.querySelector<HTMLTextAreaElement>("#coordinator-dock"), "Go on");
  await settle();
  expect(body.scrollTop).toBe(0);
});

it("offers to keep a plan once, from the second task it starts, and shows Plan in its header once on", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const offer = () => target.querySelector("[data-testid=plan-offer]");
  const ring = () => target.querySelector<HTMLButtonElement>("[data-testid=centre] [data-testid=plan-open]");
  core.say("p1", { kind: "started", reply_to: 1, task: "t1", session: "s1" });
  await settle();
  expect(offer()).toBeNull();
  expect(ring()).toBeNull();
  core.say("p1", { kind: "started", reply_to: 2, task: "t2", session: "s2" });
  await settle();
  expect(offer()?.textContent).toContain("Keep a plan so you can see where it is?");
  [...(offer()?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Keep a plan")?.click();
  await settle();
  expect(core.sent("coordinator.set_plan")[0]?.params).toEqual({ project: "p1", on: true });
  expect(memoryPage.open).toBe(true);
  memoryPage.open = false;
  await settle();
  // Keep a plan asks the Coordinator to write it, after it is on: on alone left the page empty.
  expect(core.sent("coordinator.send").map((r) => r.params.text)).toEqual([KEEP_PLAN]);
  await settle();
  expect(offer()).toBeNull();
  expect(ring()?.textContent?.trim()).toBe("Plan");
  // With stops it stays the word: the stop it is at shows in its tooltip, no count.
  core.plans.set("p1", {
    on: true,
    stops: [
      { title: "Sign in", state: "done" },
      { title: "Billing", state: "now" },
    ],
  });
  await core.call({ method: "coordinator.set_plan", params: { project: "p1", on: true } });
  await settle();
  expect(ring()?.textContent?.trim()).toBe("Plan");
  expect(ring()?.title).toBe("Plan, now: Billing");
  ring()?.click();
  expect(memoryPage.open).toBe(true);
  memoryPage.open = false;
  await settle();
  // Turned off again, it is not offered a second time.
  await core.call({ method: "coordinator.set_plan", params: { project: "p1", on: false } });
  await settle();
  expect(offer()).toBeNull();
});

it("Keep a plan opens Plan, which shows it being written and then the plan the Coordinator wrote", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.answers = "hold";
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  core.say("p1", { kind: "started", reply_to: 1, task: "t1", session: "s1" });
  core.say("p1", { kind: "started", reply_to: 2, task: "t2", session: "s2" });
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const keep = [...target.querySelectorAll("[data-testid=plan-offer] button")].find(
    (b) => b.textContent === "Keep a plan",
  );
  (keep as HTMLButtonElement | undefined)?.click();
  await settle();
  const empty = () => target.querySelector("[data-testid=plan-empty]")?.textContent?.trim();
  expect(empty()).toBe("Writing the plan…");
  const asked = core.coordinator.get("p1")?.entries.at(-1)?.id ?? 0;
  core.plans.set("p1", { on: true, goal: "Ship the beta", stops: [{ title: "Sign in", state: "now" }] });
  await core.call({ method: "coordinator.set_plan", params: { project: "p1", on: true } });
  core.say("p1", { kind: "reply", reply_to: asked, text: "Plan written." });
  await settle();
  expect(target.querySelector("[data-testid=plan-view]")?.textContent).toContain("Ship the beta");
  expect(empty()).toBeUndefined();
  memoryPage.open = false;
});

it("Keep a plan, answered without a plan, sends the person back to the conversation", async () => {
  localStorage.clear();
  const core = new FakeAgentCore();
  core.answers = "hold";
  const workspace = new Workspace();
  workspace.project = { id: "p2", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  core.say("p2", { kind: "started", reply_to: 1, task: "t1", session: "s1" });
  core.say("p2", { kind: "started", reply_to: 2, task: "t2", session: "s2" });
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  const keep = [...target.querySelectorAll("[data-testid=plan-offer] button")].find(
    (b) => b.textContent === "Keep a plan",
  );
  (keep as HTMLButtonElement | undefined)?.click();
  await settle();
  const asked = core.coordinator.get("p2")?.entries.at(-1)?.id ?? 0;
  core.say("p2", { kind: "reply", reply_to: asked, text: "What is the goal?" });
  await settle();
  const empty = target.querySelector("[data-testid=plan-empty]");
  expect(empty?.textContent).toContain("It answered in the conversation.");
  [...(empty?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Show")?.click();
  await settle();
  expect(memoryPage.open).toBe(false);
});

it("an answer that comes while the window is behind another app waits under a New line until the person is back", async () => {
  const core = new FakeAgentCore();
  core.say("p1", { kind: "you", text: "Merge it" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  window.dispatchEvent(new Event("blur"));
  const answer = core.say("p1", { kind: "reply", reply_to: 1, text: "Merged." });
  await settle();
  expect(target.querySelector("[data-testid=new-divider]")).toBeNull();
  expect(core.sent("coordinator.read")).toHaveLength(0);
  window.dispatchEvent(new Event("focus"));
  await settle();
  const divider = target.querySelector("[data-testid=new-divider]");
  expect(divider?.nextElementSibling?.getAttribute("data-entry")).toBe(String(answer.id));
  expect(core.sent("coordinator.read")).toHaveLength(1);
});

// Owner 2026-12-11: "I understood nothing here": a status whose Needs you said what to do with nothing to press.
it("gives each Needs you item of a status its press: Open the task, Archive with Undo, or an answer for the Coordinator", async () => {
  const core = new FakeAgentCore();
  const polish = core.addSession("p1", "Polish", { state: "idle" });
  const old = core.addSession("p1", "Old fix", { state: "idle" });
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  core.say("p1", { kind: "you", text: "status?" });
  const text =
    "Two things wait.\n\n## Needs you\n1. «Polish» has changes for you to look at.\n" +
    "2. «Old fix» is already in the project: archive it.\n3. Ship on Friday?";
  const reply = core.say("p1", { kind: "reply", reply_to: 1, text });
  core.say("p1", {
    kind: "needs_acts",
    reply_to: 1,
    acts: [
      { item: 1, sessions: [polish.id] },
      { item: 2, sessions: [old.id], archive: true },
    ],
  });
  await settle();
  const press = (n: number) =>
    target.querySelectorAll<HTMLElement>(`[data-entry="${reply.id}"] [data-testid=needs-card]`)[n - 1];
  const act = (n: number) => press(n)?.querySelector<HTMLButtonElement>("[data-testid=needs-act]");
  expect([act(1)?.textContent, act(2)?.textContent, act(3)]).toEqual(["Open", "Archive", null]);
  act(2)?.click();
  await settle();
  expect(act(2)?.textContent).toBe("Undo");
  act(2)?.click();
  await settle();
  expect(act(2)?.textContent).toBe("Archive");
  // The Coordinator's own question takes the answer where it stands, as the person's next message.
  const field = press(3)?.querySelector<HTMLInputElement>("input");
  if (!field) throw new Error("no answer field");
  field.value = "Yes";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
  field.form?.requestSubmit();
  await settle();
  expect(core.sent("coordinator.send").at(-1)?.params).toMatchObject({
    project: "p1",
    text: "> Ship on Friday?\n\nYes",
  });
  act(1)?.click();
  expect(workspace.selected).toBe(polish.id);
});

// Every kind's case is checked against firstUnread in thread.test.ts; here the page, one case of each sort.
it.each([
  { said: { kind: "reply", reply_to: 1, text: "Pushed." }, news: true },
  { said: { kind: "next", reply_to: 1, steps: ["Show the diff"] }, news: false },
  { said: newsCases.cases.find((c) => c.said.kind === "report" && "quiet" in c.said)?.said, news: false },
] as { said: Said; news: boolean }[])(
  "draws New over a $said.kind that comes meanwhile only when it is news",
  async ({ said, news }) => {
    const core = new FakeAgentCore();
    core.say("p1", { kind: "you", text: "Merge it" });
    core.say("p1", { kind: "reply", reply_to: 1, text: "Merged." });
    // Read before: only what comes while the window is behind can be new.
    const log = core.coordinator.get("p1");
    if (log) log.read = 2;
    const workspace = new Workspace();
    workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
    app = mount(TestHost, { target, props: { transport: core, workspace } });
    await settle();
    window.dispatchEvent(new Event("blur"));
    const came = core.say("p1", said);
    await settle();
    window.dispatchEvent(new Event("focus"));
    await settle();
    const divider = target.querySelector("[data-testid=new-divider]");
    expect(divider?.nextElementSibling?.getAttribute("data-entry") ?? null).toBe(news ? String(came.id) : null);
  },
);
