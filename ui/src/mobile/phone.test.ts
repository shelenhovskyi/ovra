import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { openForPerson } from "../agents/fake-core";
import type {
  BoardEntry,
  CoordinatorEntry,
  CoreEvent,
  PermissionRequest,
  PolicyRule,
  Request,
  ReviewItem,
  SessionInfo,
  Task,
} from "../lib/protocol";
import type { Transport } from "../lib/transport";
import Answered from "./Answered.svelte";
import App from "./App.svelte";
import ApprovalCard from "./ApprovalCard.svelte";
import CoordinatorScreen from "./Coordinator.svelte";
import { memoryStore } from "./identity";
import { Phone, utcOffset } from "./phone.svelte";
import { pushSupport } from "./push";
import QuestionCard from "./QuestionCard.svelte";
import { parseRoute } from "./route";
import TaskScreen from "./Task.svelte";
import TasksScreen from "./Tasks.svelte";
import { groupTasks, phoneTasks } from "./tasks";

const session = (id: string, state: SessionInfo["status"]["state"]): SessionInfo =>
  ({
    id,
    project: "p1",
    agent: "claude",
    mode: "direct",
    status: state === "failed" ? { state, message: "x" } : { state },
    title: `Task ${id}`,
  }) as SessionInfo;

const ask = (id: string, on: string): PermissionRequest => ({
  id,
  session: on,
  project: "p1",
  tool: "Bash",
  input: { command: "ls -la" },
  call: { kind: "execute", command: "ls -la" },
  title: null,
});

/** "Change access from the phone", as the fake computer answers it. */
let phoneAccess = false;

function fake(
  sessions: SessionInfo[],
  pending: PermissionRequest[] = [],
  tasks: Task[] = [],
  board: BoardEntry[] = [],
  projects = [{ id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true }],
  { reviews = [], said = [] }: { reviews?: ReviewItem[]; said?: CoordinatorEntry[] } = {},
) {
  const sent: Request[] = [];
  const listeners = new Set<(e: CoreEvent) => void>();
  const transport: Transport = {
    call: ((request: Request) => {
      sent.push(request);
      const data = (() => {
        switch (request.method) {
          case "projects.list":
            return projects;
          case "projects.groups":
            return [{ id: "g1", name: "spark", projects: ["p1"] }];
          case "projects.shown":
            return null;
          case "power.get":
          case "power.set_mode":
            return { mode: request.method === "power.set_mode" ? request.params.mode : "off", awake: false };
          case "agents.list":
            return sessions.filter((s) => s.project === request.params.project);
          case "permissions.pending":
            return pending;
          case "agents.capacity":
            return { working: 1, limit: 3, queued: 0, research_working: 0, research_limit: 2, waiting: [] };
          case "orchestration.list":
            return tasks;
          case "board.list":
            return { entries: board, next: board.length, open_for_person: openForPerson(board) };
          case "board.answer":
            return {
              id: "b9",
              author: { kind: "person" },
              body: { kind: "answer", question: request.params.question, text: request.params.text },
            };
          case "board.post":
            return { id: "b10", author: { kind: "person" }, body: { kind: "note", text: request.params.text } };
          case "agents.transcript":
            return { messages: [{ kind: "user_text", text: "Fix it", from: "person" }], seq: 1 };
          case "review.list":
            return reviews;
          case "coordinator.history":
            return { entries: said, unread: 0, answering: [], decides: "asks" };
          case "agents.access_switches":
            return { phone_access: phoneAccess, machine_bypass: false, machine_unsandboxed: false };
          default:
            return [];
        }
      })();
      return Promise.resolve({ type: request.method, data });
    }) as Transport["call"],
    onEvent: (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
  };
  const emit = (event: CoreEvent) => {
    for (const listener of listeners) listener(event);
  };
  return { transport, sent, emit };
}

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  vi.useRealTimers();
});

it("loads every project and sorts its tasks into needs you, working and finished", async () => {
  const { transport, sent, emit } = fake(
    [session("a", "waiting_for_approval"), session("b", "working"), session("c", "idle")],
    [ask("r1", "a")],
  );
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  await vi.waitFor(() => expect(phone.approvals.pending).toHaveLength(1));
  const leads = () => {
    const groups = groupTasks(phoneTasks(phone));
    return {
      needs: groups.needs.map((t) => t.lead),
      working: groups.working.map((t) => t.lead),
      finished: groups.finished.map((t) => t.lead),
    };
  };
  expect(leads()).toEqual({ needs: ["a"], working: ["b"], finished: ["c"] });
  expect(phone.capacity.get("p1")?.limit).toBe(3);
  expect(sent.map((r) => r.method)).not.toContain("agents.start");

  emit({ type: "agents.status", data: { session: "b", project: "p1", status: { state: "idle" } } });
  expect(leads().finished).toEqual(["b", "c"]);
  emit({ type: "power.changed", data: { mode: "always", awake: true } });
  expect(phone.power?.mode).toBe("always");

  await phone.loadTranscript("a");
  // The reply to agents.transcript can overtake the event of a message it holds: that one is not added again.
  emit({
    type: "agents.message",
    data: { session: "a", message: { kind: "user_text", text: "Fix it", from: "person" }, seq: 1 },
  });
  emit({ type: "agents.message", data: { session: "a", message: { kind: "assistant_text", text: "On it" }, seq: 2 } });
  expect(phone.transcripts.get("a")).toHaveLength(2);

  await phone.reply("a", "go on");
  await phone.interrupt("a");
  await phone.setMode("while_agents_work");
  expect(sent.slice(-3)).toEqual([
    { method: "agents.send", params: { session: "a", text: "go on" } },
    { method: "agents.interrupt", params: { session: "a" } },
    { method: "power.set_mode", params: { mode: "while_agents_work" } },
  ]);
});

it("lists what the computer's window shows, finished tasks folded into N done", async () => {
  const projects = [
    { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true },
    { id: "p2", name: "closed", root: "/closed", last_opened_ms: null, trusted: true },
  ];
  const stopped = (id: string, project = "p1") => ({ ...session(id, "stopped"), project });
  const { transport, emit, sent } = fake(
    [session("a", "working"), stopped("b"), stopped("c"), stopped("gone"), stopped("x", "p2")],
    [],
    [],
    [],
    projects,
  );
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  // Groups load with the projects: the Coordinator tab offers Home and each group.
  expect(phone.groups.map((g) => g.name)).toEqual(["spark"]);
  emit({ type: "projects.shown", data: { projects: ["p1"], hidden: ["gone"] } });
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TasksScreen, { target, props: { phone } });
  flushSync();
  const names = () => [...target.querySelectorAll("[data-testid=project] .row")].map((r) => r.textContent?.trim());
  expect([...target.querySelectorAll("[data-testid=project] .title[id]")].map((t) => t.textContent)).toEqual(["demo"]);
  // The row has no state word: its glyph says it, its label names it.
  expect(names()).toEqual(["Task a", "2 done"]);
  expect(target.querySelector("a.row")?.getAttribute("aria-label")).toBe("Task a, Working");
  expect(target.querySelector(".chip")?.textContent?.replace(/\s+/g, " ")).toBe("All 3");
  (target.querySelector("[data-testid=done]") as HTMLButtonElement).click();
  flushSync();
  expect(names()).toEqual(["Task a", "2 done", "Task b", "Task c"]);
  (target.querySelector("[data-testid=done]") as HTMLButtonElement).click();
  target.remove();
  // A project the window opened that the phone has not read yet: it reads again.
  const lists = () => sent.filter((r) => r.method === "projects.list").length;
  const before = lists();
  emit({ type: "projects.shown", data: { projects: ["p1", "new"], hidden: [] } });
  expect(lists()).toBe(before + 1);
});

it("draws a working task's plan in its ring, as the computer does, with no 2/5 beside the title", async () => {
  const steps = [
    { text: "a", state: "done" },
    { text: "b", state: "now" },
    { text: "c", state: "next" },
  ];
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [], steps } as unknown as Task];
  const { transport } = fake([session("c", "working")], [], tasks);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TasksScreen, { target, props: { phone } });
  flushSync();
  const row = target.querySelector("a.row");
  expect(row?.textContent?.trim()).toBe("Task c");
  expect(row?.getAttribute("aria-label")).toBe("Task c, Working, 1 of 3 steps done");
  expect(row?.querySelector("[data-progress]")?.getAttribute("data-progress")).toBe("1/3");
  target.remove();
});

it("a project that cannot load hides only itself", async () => {
  const projects = [
    { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true },
    { id: "gone", name: "moved", root: "/moved", last_opened_ms: null, trusted: true },
  ];
  const { transport } = fake([session("a", "working")], [], [], [], projects);
  const call = transport.call as (request: Request) => Promise<unknown>;
  const failing = (request: Request) =>
    request.method === "review.list" && request.params.project === "gone"
      ? Promise.reject(new Error("cannot run git: No such file or directory (os error 2)"))
      : call(request);
  transport.call = failing as unknown as Transport["call"];
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  expect(phone.error).toBeNull();
  expect(phoneTasks(phone).map((t) => t.lead)).toEqual(["a"]);
});

it("a project that fails to read again keeps what it showed, with no error over every screen", async () => {
  const { transport, emit } = fake([session("a", "working")]);
  const call = transport.call as (request: Request) => Promise<unknown>;
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const reads = { failed: 0 };
  transport.call = ((request: Request) => {
    if (request.method !== "review.list") return call(request);
    reads.failed++;
    return Promise.reject(new Error("Git was not found on this computer."));
  }) as unknown as Transport["call"];
  emit({ type: "review.changed", data: { project: "p1" } } as never);
  await vi.waitFor(() => expect(reads.failed).toBe(1));
  await Promise.resolve();
  expect(phone.error).toBeNull();
  expect(phoneTasks(phone).map((t) => t.lead)).toEqual(["a"]);
});

it("arms Allow only after 500 ms and offers no Always allow where the request has no rule", async () => {
  vi.useFakeTimers();
  const { transport, sent } = fake([session("a", "waiting_for_approval")], [ask("r1", "a")]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.approvals.pending).toHaveLength(1));
  const target = document.createElement("div");
  document.body.append(target);
  const request = phone.approvals.pending[0];
  if (!request) throw new Error("no request");
  app = mount(ApprovalCard, { target, props: { phone, request } });
  flushSync();
  expect(target.querySelector("h2")?.textContent).toBe("Run ls -la");
  expect(target.querySelector("[data-testid=always]")).toBeNull();
  const allow = [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Allow");
  allow?.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(sent.some((r) => r.method === "permissions.answer")).toBe(false);
  await vi.advanceTimersByTimeAsync(500);
  flushSync();
  allow?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "permissions.answer", params: { id: "r1", decision: "allow" } }),
  );
  target.remove();
});

it("shows a task's questions for the person and answers one with a tap, after the card arms", async () => {
  vi.useFakeTimers();
  const question: BoardEntry = {
    id: "b1",
    author: { kind: "coordinator" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Keep the flag?",
      options: ["Keep", "Drop"],
      recommended: 1,
      reason: "Nobody uses it",
      consequences: ["Old configs work", "Less to test"],
    },
  };
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent, emit } = fake([session("c", "idle")], [], tasks, [question]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.questions.get("t1")).toEqual([question]));
  expect(groupTasks(phoneTasks(phone)).needs.map((t) => t.note)).toEqual(["1 question"]);

  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: question } });
  flushSync();
  const buttons = [...target.querySelectorAll("button")];
  expect(buttons.map((b) => [b.textContent?.trim(), b.classList.contains("primary")])).toEqual([
    ["Keep Old configs work", false],
    ["Drop Less to test", true],
    ["Other", false],
    ["Skip", false],
  ]);
  buttons[1]?.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(sent.some((r) => r.method === "board.answer")).toBe(false);
  await vi.advanceTimersByTimeAsync(500);
  buttons[1]?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "board.answer", params: { task: "t1", question: "b1", text: "Drop" } }),
  );
  await vi.waitFor(() => expect(phone.questions.size).toBe(0));
  // Another window's answer arrives as an event and is not added twice.
  emit({
    type: "board.changed",
    data: {
      project: "p1",
      task: "t1",
      entry: { id: "b9", author: { kind: "person" }, body: { kind: "answer", question: "b1", text: "Drop" } },
      open_for_person: [],
    },
  });
  expect(phone.boards.get("t1")).toHaveLength(2);
  target.remove();
});

it("names the part that asks, and Skip answers a question that no longer matters", async () => {
  vi.useFakeTimers();
  const question: BoardEntry = {
    id: "b3",
    author: { kind: "worker", name: "apple-button" },
    body: { kind: "question", to: { kind: "person" }, text: "Black or white?", options: ["Black", "White"] },
  } as BoardEntry;
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent } = fake([session("c", "idle")], [], tasks, [question]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.questions.get("t1")).toEqual([question]));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: question } });
  flushSync();
  expect(target.querySelector("[data-testid=question-asker]")?.textContent).toBe("apple-button asks");
  await vi.advanceTimersByTimeAsync(500);
  target.querySelector<HTMLButtonElement>("[data-testid=question-skip]")?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "board.answer", params: { task: "t1", question: "b3", text: "Skipped" } }),
  );
  target.remove();
});

it("answers a question without options in words, on the board", async () => {
  const question: BoardEntry = {
    id: "b2",
    author: { kind: "coordinator" },
    body: { kind: "question", to: { kind: "person" }, text: "Which name?" },
  };
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent } = fake([session("c", "idle")], [], tasks, [question]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.questions.get("t1")).toEqual([question]));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: question } });
  flushSync();
  const input = target.querySelector("input");
  if (!input) throw new Error("no field");
  input.value = "  Ovra  ";
  input.dispatchEvent(new Event("input"));
  flushSync();
  target.querySelector("form")?.requestSubmit();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "board.answer", params: { task: "t1", question: "b2", text: "Ovra" } }),
  );
  target.remove();
});

it("reads routes and where push works", () => {
  expect(parseRoute("#/task/a%2Fb")).toEqual({ screen: "task", session: "a/b" });
  expect(parseRoute("#/computer")).toEqual({ screen: "computer" });
  expect(parseRoute("#/coordinator")).toEqual({ screen: "coordinator" });
  expect(parseRoute("#/coordinator/p1")).toEqual({ screen: "coordinator", project: "p1" });
  expect(parseRoute("#/tasks")).toEqual({ screen: "tasks" });
  expect(parseRoute("#/ask/r1")).toEqual({ screen: "ask", request: "r1" });
  expect(parseRoute("#/review/s1")).toEqual({ screen: "review", session: "s1" });
  expect(parseRoute("#/approval/r1")).toEqual({ screen: "home" });
  expect(parseRoute("#pair=x")).toEqual({ screen: "home" });
  const env = { serviceWorker: true, pushManager: true, notification: true, standalone: false, appleMobile: true };
  expect(pushSupport(env)).toBe("ready");
  expect(pushSupport({ ...env, pushManager: false })).toBe("add_to_home_screen");
  expect(pushSupport({ ...env, pushManager: false, appleMobile: false })).toBe("unsupported");
});

it("Safari on an iPhone leaves the code for the Home Screen app, which also takes a pasted link", async () => {
  const origin = location.origin;
  const target = document.body.appendChild(document.createElement("div"));
  let left: string | null = null;
  const post = ((_url: string, init?: RequestInit) => {
    if (init?.method === "POST") {
      left = (JSON.parse(String(init.body)) as { secret: string }).secret;
      return Promise.resolve(new Response(null, { status: 204 }));
    }
    const body = left ? JSON.stringify({ secret: left }) : null;
    left = null;
    return Promise.resolve(new Response(body, { status: body ? 200 : 404 }));
  }) as unknown as typeof fetch;
  history.replaceState(null, "", "/#pair=AbCdEfGhIjKlMnOpQrStUv");
  const safari = { standalone: false, appleMobile: true };
  app = mount(App, { target, props: { store: memoryStore(), origin, homeScreen: safari, post } });
  await vi.waitFor(() => expect(target.querySelector('[data-testid="home-screen-first"]')).not.toBeNull());
  expect(target.querySelector("#pair-link")).toBeNull();
  await vi.waitFor(() => expect(left).toBe("AbCdEfGhIjKlMnOpQrStUv"));
  unmount(app);

  // Added to the Home Screen: the app takes the code Safari left.
  const homeScreen = { standalone: true, appleMobile: true };
  app = mount(App, { target, props: { store: memoryStore(), origin, homeScreen, post } });
  await vi.waitFor(() => expect(target.querySelector("#pair-title")).not.toBeNull());
  expect(target.querySelector('[data-testid="home-screen-first"]')).toBeNull();
  expect(left).toBeNull();
  unmount(app);

  // Without it, a pasted link, and a reason when it is not one.
  app = mount(App, { target, props: { store: memoryStore(), origin, homeScreen, post } });
  await vi.waitFor(() => expect(target.querySelector("#unpaired")).not.toBeNull());
  const input = target.querySelector<HTMLInputElement>("#pair-link");
  const form = input?.form;
  if (!input || !form) throw new Error("no paste form");
  input.value = "https://elsewhere.example/#pair=AbCdEfGhIjKlMnOpQrStUv";
  input.dispatchEvent(new Event("input"));
  form.requestSubmit();
  flushSync();
  expect(target.querySelector('[role="alert"]')?.textContent).toContain("for elsewhere.example");
  input.value = `${origin}/#pair=AbCdEfGhIjKlMnOpQrStUv`;
  input.dispatchEvent(new Event("input"));
  form.requestSubmit();
  flushSync();
  expect(target.querySelector("#pair-title")).not.toBeNull();
  target.remove();
});

it("shows an action with its title, the text under it and Done with its fallback", async () => {
  vi.useFakeTimers();
  const action: BoardEntry = {
    id: "b2",
    author: { kind: "worker", name: "manual-run" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Sign in as test2 on the simulator.",
      title: "Sign in on the simulator",
      done: "Signed in",
      fallback: "I can't sign in",
    },
  };
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent } = fake([session("c", "idle")], [], tasks, [action]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.questions.get("t1")).toEqual([action]));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: action } });
  flushSync();
  expect([target.querySelector("h2")?.textContent, target.querySelector(".more")?.textContent]).toEqual([
    "Sign in on the simulator",
    "Sign in as test2 on the simulator.",
  ]);
  const buttons = [...target.querySelectorAll("button")];
  expect(buttons.map((b) => [b.textContent?.trim(), b.classList.contains("primary")])).toEqual([
    ["Signed in", true],
    ["I can't sign in", false],
    ["Other", false],
    ["Skip", false],
  ]);
  // The field for words waits under Other, as on the computer's cards.
  expect(target.querySelector("input")).toBeNull();
  buttons[2]?.click();
  flushSync();
  expect(target.querySelector("input")?.getAttribute("aria-label")).toBe("Answer in your words");
  await vi.advanceTimersByTimeAsync(500);
  buttons[0]?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "board.answer", params: { task: "t1", question: "b2", text: "Signed in" } }),
  );
  target.remove();
});

it("offers Always allow with the request's own rule, never for a key or with saved answers", async () => {
  vi.useFakeTimers();
  const rule: PolicyRule = { tool: "Bash", match: "npm test", exact: true, action: "auto" };
  const test: PermissionRequest = {
    ...ask("r1", "a"),
    input: { command: "npm test" },
    call: { kind: "execute", command: "npm test" },
    always: rule,
  };
  const key: PermissionRequest = { ...ask("r2", "a"), tool: "UseKey", input: { key: "github" }, always: rule };
  const saved: PermissionRequest = { ...test, id: "r3", always_needs_saved_answers: true };
  const { transport, sent } = fake([session("a", "waiting_for_approval")], [test, key, saved]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.approvals.pending).toHaveLength(3));
  const target = document.createElement("div");
  document.body.append(target);
  for (const request of [key, saved]) {
    app = mount(ApprovalCard, { target, props: { phone, request } });
    flushSync();
    expect(target.querySelector("[data-testid=always]"), request.id).toBeNull();
    unmount(app);
  }
  app = mount(ApprovalCard, { target, props: { phone, request: test } });
  flushSync();
  const always = target.querySelector<HTMLButtonElement>("[data-testid=always]");
  expect(always?.textContent?.trim()).toBe("Always allow");
  expect(target.querySelector(".covers")?.textContent).toBe(
    "Always allow covers exactly this command in this project.",
  );
  await vi.advanceTimersByTimeAsync(500);
  always?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({
      method: "permissions.answer",
      params: { id: "r1", decision: "allow", always: true },
    }),
  );
  target.remove();
});

it("an agreement the phone may make shows its items and Agree applies them before it answers", async () => {
  vi.useFakeTimers();
  const question: BoardEntry = {
    id: "b4",
    author: { kind: "worker", name: "w" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Build on the device?",
      agreement: true,
      settings: [{ key: "folder", path: "/opt/sdk" }, { key: "push_branch" }],
    },
  };
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent } = fake([session("c", "idle")], [], tasks, [question]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: question } });
  flushSync();
  expect(
    [...target.querySelectorAll("[data-testid=settings-request] li > span:first-child")].map((l) => l.textContent),
  ).toEqual(["Let this task read /opt/sdk", "Push its agents' own branches without asking"]);
  await vi.advanceTimersByTimeAsync(500);
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Agree")?.click();
  await vi.waitFor(() => expect(sent.at(-1)?.method).toBe("board.answer"));
  expect(sent.slice(-3)).toEqual([
    { method: "agents.grant", params: { session: "c", path: "/opt/sdk", write: false } },
    { method: "agents.agree", params: { session: "c", item: { key: "push_branch" } } },
    {
      method: "board.answer",
      params: {
        task: "t1",
        question: "b4",
        text: "Applied: Let this task read /opt/sdk; Push its agents' own branches without asking.",
      },
    },
  ]);
  target.remove();
});

it("a settings request the phone may not make is answered on the computer: no options and no answer box", async () => {
  const question: BoardEntry = {
    id: "b3",
    author: { kind: "worker", name: "w" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Let this task run as you?",
      settings: [{ key: "task_access", level: "bypass" }],
    },
  };
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport } = fake([session("c", "idle")], [], tasks, [question]);
  const phone = new Phone(transport);
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: question } });
  flushSync();
  expect(target.querySelectorAll("button, input")).toHaveLength(0);
  expect(target.textContent).toContain("Answer it on your computer.");
  target.remove();
});

it("with Change access from the phone, Bypass is applied from the phone and set on the task", async () => {
  vi.useFakeTimers();
  phoneAccess = true;
  const question: BoardEntry = {
    id: "b3",
    author: { kind: "worker", name: "w" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Let this task run as you?",
      settings: [{ key: "task_access", level: "bypass" }],
    },
  };
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent } = fake([session("c", "idle")], [], tasks, [question]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.changeAccess).toBe(true));
  phoneAccess = false;
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(QuestionCard, { target, props: { phone, task: "t1", entry: question } });
  flushSync();
  await vi.advanceTimersByTimeAsync(500);
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Apply")?.click();
  await vi.waitFor(() => expect(sent.at(-1)?.method).toBe("board.answer"));
  expect(sent.at(-2)).toEqual({ method: "agents.set_access", params: { session: "c", level: "bypass" } });
  target.remove();
});

it("shows what Ovra decided after 30 minutes, and Change leaves the note the desktop reads", async () => {
  const now = Date.now();
  const board: BoardEntry[] = [
    {
      id: "b1",
      author: { kind: "coordinator" },
      body: {
        kind: "question",
        to: { kind: "person" },
        text: "Index when?",
        options: ["On start", "Later"],
        recommended: 1,
      },
      at_ms: now - 40 * 60_000,
    },
    {
      id: "b2",
      author: { kind: "ovra" },
      body: { kind: "answer", question: "b1", text: "Later", taken: "waited" },
      at_ms: now - 60_000,
    },
  ];
  const tasks = [{ id: "t1", project: "p1", coordinator: "c", workers: [] } as unknown as Task];
  const { transport, sent } = fake([session("c", "idle")], [], tasks, board);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.boards.get("t1")).toHaveLength(2));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(Answered, { target, props: { phone, task: "t1", lead: "c" } });
  flushSync();
  expect(target.querySelector("[data-testid=answered]")?.textContent).toContain("Decided for you after 30 minutes");
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Change")?.click();
  flushSync();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "On start")?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({
      method: "board.post",
      params: { task: "t1", text: 'Changed my answer to b1 ("Index when?"): On start' },
    }),
  );
  // Changed: the line goes away, as on the desktop.
  await vi.waitFor(() => expect(target.querySelector("[data-testid=answered]")).toBeNull());
  target.remove();
});

it("says a task's state once: the project named once and the command in mono", async () => {
  const projects = [
    { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: true },
    { id: "p2", name: "other", root: "/other", last_opened_ms: null, trusted: true },
  ];
  const { transport } = fake([session("a", "waiting_for_approval")], [ask("r1", "a")], [], [], projects);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.approvals.pending).toHaveLength(1));
  await vi.waitFor(() => expect(phone.projects).toHaveLength(2));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TaskScreen, { target, props: { phone, session: "a" } });
  flushSync();
  const state = target.querySelector("[data-testid=agent-state]");
  expect(state?.textContent?.replace(/\s+/g, " ").trim()).toBe("Wants approval · Run ls -la");
  expect(state?.querySelector("code")?.textContent).toBe("ls -la");
  // The project is named once, beside Back, with its mark.
  const back = target.querySelector("a.back");
  expect([back?.getAttribute("href"), back?.querySelector(".mark")?.textContent, back?.textContent]).toEqual([
    "#/tasks",
    "DE",
    "Back DEdemo",
  ]);
  target.remove();
});

it("tells the Coordinator, starts what it proposed, keeps work, undoes it and approves a plan", async () => {
  const said: CoordinatorEntry[] = [
    { id: 1, at_ms: 0, kind: "you", text: "Add a dark theme" },
    { id: 2, at_ms: 0, kind: "proposed", reply_to: 1 },
  ];
  const review = {
    id: "v1",
    project: "p1",
    session: "a",
    state: "open",
    files: [{ path: "a.rs", kind: "modified", additions: 2, deletions: 1 }],
    fingerprint: "f1",
    can_undo_keep: false,
    git_changes: [],
  } as unknown as ReviewItem;
  const planning = { ...session("b", "idle"), planning: true };
  const { transport, sent, emit } = fake([session("a", "idle"), planning], [], [], [], undefined, {
    reviews: [review],
    said,
  });
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const target = document.createElement("div");
  document.body.append(target);

  app = mount(CoordinatorScreen, { target, props: { phone } });
  await vi.waitFor(() => expect(target.querySelector("[data-testid=proposal]")).not.toBeNull());
  const textarea = target.querySelector("textarea") as HTMLTextAreaElement;
  textarea.value = "Fix the login";
  textarea.dispatchEvent(new Event("input"));
  target.querySelector("form")?.requestSubmit();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Start")?.click();
  await vi.waitFor(() =>
    expect(sent.filter((r) => r.method.startsWith("coordinator.") && r.method !== "coordinator.history")).toEqual([
      { method: "coordinator.send", params: { project: "p1", text: "Fix the login" } },
      { method: "coordinator.start", params: { project: "p1", reply_to: 1 } },
    ]),
  );
  unmount(app);

  // Keep without a commit, then Undo once it shows as kept.
  app = mount(TaskScreen, { target, props: { phone, session: "a" } });
  flushSync();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Keep")?.click();
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "review.approve", params: { id: "v1", commit: null, fingerprint: "f1" } }),
  );
  const keep = [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Keep");
  await vi.waitFor(() => expect(keep?.getAttribute("aria-disabled")).toBe("false"));
  phone.reviews = [{ ...review, state: "approved", can_undo_keep: true }];
  flushSync();

  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Undo")?.click();
  await vi.waitFor(() => expect(sent.at(-1)).toEqual({ method: "review.undo_keep", params: { id: "v1" } }));
  unmount(app);

  app = mount(TaskScreen, { target, props: { phone, session: "b" } });
  flushSync();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Approve plan")?.click();
  await vi.waitFor(() => expect(sent.at(-1)).toEqual({ method: "agents.approve_plan", params: { session: "b" } }));
  emit({ type: "agents.planning", data: { session: "b", planning: false } });
  flushSync();
  expect(target.querySelector("[data-testid=plan-ready]")).toBeNull();
  target.remove();
});

it("edits the person's own words with a long press, in the Coordinator and in a task", async () => {
  const said: CoordinatorEntry[] = [{ id: 1, at_ms: 0, kind: "you", text: "Add a dark theme", edited: true }];
  const { transport, sent } = fake([session("a", "idle")], [], [], [], undefined, { said });
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const target = document.createElement("div");
  document.body.append(target);
  const hold = (node: Element | null | undefined) => {
    const down = new Event("pointerdown", { bubbles: true });
    Object.assign(down, { pointerType: "touch", clientX: 0, clientY: 0 });
    node?.dispatchEvent(down);
    node?.dispatchEvent(new Event("contextmenu", { bubbles: true, cancelable: true }));
    flushSync();
  };
  const save = (text: string) => {
    const field = target.querySelector<HTMLTextAreaElement>("[data-testid=edit-field]");
    if (!field) throw new Error("no edit field");
    field.value = text;
    field.dispatchEvent(new Event("input"));
    target.querySelector<HTMLButtonElement>("[data-testid=edit-save]")?.click();
  };

  app = mount(CoordinatorScreen, { target, props: { phone } });
  await vi.waitFor(() => expect(target.querySelector(".you")).not.toBeNull());
  expect(target.querySelector(".you .edited")?.textContent).toBe("edited");
  hold(target.querySelector(".you span"));
  save("Add a light theme");
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({
      method: "coordinator.edit",
      params: { project: "p1", id: 1, text: "Add a light theme" },
    }),
  );
  unmount(app);

  app = mount(TaskScreen, { target, props: { phone, session: "a" } });
  await vi.waitFor(() => expect(target.querySelector(".you span")).not.toBeNull());
  hold(target.querySelector(".you span"));
  save("Fix it all");
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "agents.edit_sent", params: { session: "a", seq: 1, text: "Fix it all" } }),
  );
  target.remove();
});

it("sets how much the Coordinator decides alone", async () => {
  const { transport, sent } = fake([]);
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(CoordinatorScreen, { target, props: { phone } });
  const select = () => target.querySelector<HTMLSelectElement>("select[aria-label=Decides]");
  await vi.waitFor(() => expect(select()?.value).toBe("asks"));
  const picked = select();
  if (!picked) throw new Error("no select");
  picked.value = "alone";
  picked.dispatchEvent(new Event("change", { bubbles: true }));
  await vi.waitFor(() =>
    expect(sent.at(-1)).toEqual({ method: "coordinator.set_decides", params: { project: "p1", decides: "alone" } }),
  );
  target.remove();
});

it("discards from the phone and undoes it", async () => {
  const review = {
    id: "v1",
    project: "p1",
    session: "a",
    state: "open",
    files: [{ path: "a.rs", kind: "modified", additions: 2, deletions: 1 }],
    fingerprint: "f1",
    can_undo: false,
    can_undo_keep: false,
    git_changes: [],
  } as unknown as ReviewItem;
  const { transport, sent } = fake([session("a", "idle")], [], [], [], undefined, { reviews: [review] });
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.loaded).toBe(true));
  const target = document.createElement("div");
  document.body.append(target);
  app = mount(TaskScreen, { target, props: { phone, session: "a" } });
  flushSync();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Discard")?.click();
  await vi.waitFor(() => expect(sent.at(-1)).toEqual({ method: "review.reject", params: { id: "v1" } }));
  await vi.waitFor(() =>
    expect(
      [...target.querySelectorAll("button")]
        .find((b) => b.textContent?.trim() === "Discard")
        ?.getAttribute("aria-disabled"),
    ).toBe("false"),
  );
  phone.reviews = [{ ...review, state: "rejected", can_undo: true }];
  flushSync();
  [...target.querySelectorAll("button")].find((b) => b.textContent?.trim() === "Undo")?.click();
  await vi.waitFor(() => expect(sent.at(-1)).toEqual({ method: "review.undo_reject", params: { id: "v1" } }));
  target.remove();
});

it("stops every working task, asks a task to ask first, and moves quiet hours with the phone's clock", async () => {
  const { transport, sent } = fake([
    session("a", "working"),
    session("b", "idle"),
    session("c", "waiting_for_approval"),
  ]);
  // Set an hour east of here, as after a flight or a change to summer time.
  let kept: unknown = { from: 23 * 60, to: 8 * 60, offset: utcOffset() + 60 };
  const core = transport.call;
  transport.call = ((request: Request) => {
    if ((request.method as string) !== "phone.quiet") return core(request);
    sent.push(request);
    const asked = (request as unknown as { params?: { quiet: unknown } }).params;
    if (!asked) return Promise.resolve({ quiet: kept });
    kept = asked.quiet;
    return Promise.resolve(null);
  }) as Transport["call"];
  const phone = new Phone(transport);
  await vi.waitFor(() => expect(phone.quiet).toEqual({ from: 23 * 60, to: 8 * 60, offset: utcOffset() }));
  expect(kept).toEqual(phone.quiet);

  expect(await phone.stopAll()).toBe(2);
  expect(sent.filter((r) => r.method === "agents.stop").map((r) => r.params)).toEqual([
    { session: "a" },
    { session: "c" },
  ]);

  await phone.tell("p1", "Fix the login", true);
  expect(sent.at(-1)).toEqual({
    method: "coordinator.send",
    params: { project: "p1", text: "Fix the login", access: "ask_first" },
  });

  expect(await phone.setQuiet(null)).toBe(true);
  expect(kept).toBeNull();
  expect(phone.quiet).toBeNull();
});
