import { describe, expect, it } from "vitest";
import type { SessionRole } from "../agents/sessions.svelte";
import type {
  AgentStatus,
  BoardEntry,
  PermissionRequest,
  ReviewItem,
  ReviewState,
  SessionId,
  SessionInfo,
  Step,
} from "../lib/protocol";
import { agentsLine, type Card, cards, duration, type Facts, settledLine, sinceText, stepsDone } from "./cards";

const session = (id: SessionId, status: AgentStatus, more: Partial<SessionInfo> = {}): SessionInfo => ({
  id,
  project: "p1",
  agent: "claude",
  mode: "isolated",
  status,
  title: `Task ${id}`,
  usage: { input_tokens: 0, output_tokens: 0, cost_micro_usd: null },
  resumable: false,
  billing: null,
  sandbox: null,
  sandbox_reported: false,
  account: null,
  started_ms: 1_000,
  status_since_ms: 2_000,
  ...more,
});

const review = (id: SessionId, state: ReviewState, more: Partial<ReviewItem> = {}): ReviewItem => ({
  id: `r-${id}`,
  project: "p1",
  session: id,
  mode: "isolated",
  state,
  summary: null,
  ready_ms: 3_000,
  files: [
    {
      path: "src/a.rs",
      kind: "modified",
      from: null,
      by: "agent",
      additions: 3,
      deletions: 1,
      blocked: false,
      protected: false,
    },
  ],
  can_undo: false,
  not_copied: [],
  can_undo_take: false,
  can_undo_discard: false,
  can_undo_keep: false,
  can_publish_kept: false,
  fingerprint: null,
  git_changes: [],
  git_unchecked: false,
  ...more,
});

const request = (id: string, session: SessionId): PermissionRequest => ({
  id,
  session,
  project: "p1",
  tool: "Bash",
  input: { command: "cargo test" },
  call: { kind: "execute", command: "cargo test" },
  title: null,
  asked_ms: 4_000,
});

const worker = (task: string, coordinator: SessionId | null, name: string, more: Partial<SessionRole> = {}) =>
  ({
    kind: "worker",
    task,
    name,
    branch: `ovra/${name}`,
    worktree: `/w/${name}`,
    kept: null,
    disk: null,
    setup: null,
    waiting: null,
    included: [],
    coordinator,
    attempt: null,
    after: null,
    ...more,
  }) as SessionRole;

function facts(more: Partial<Facts> & { sessions: SessionInfo[] }): Facts {
  const reviews = more.reviews ?? new Map();
  return {
    roles: new Map(),
    reviews,
    approvals: [],
    questions: () => [],
    waitsForReview: (id) => {
      const item = reviews.get(id);
      // As `AgentSessions.waitsForReview`: an open item waits only with changes.
      return (item?.state === "open" && item.files.length > 0) || item?.state === "partly_approved";
    },
    setupFailed: () => false,
    label: (id) => (more.sessions.find((s) => s.id === id)?.status.state === "working" ? "Working" : "Done"),
    ...more,
  };
}

const brief = (c: Card) => [c.word, c.column, c.line, c.since];

describe("one session's card in every core state (inventory 2.1)", () => {
  const rows: [string, AgentStatus, ReviewState | null, (string | number | null)[]][] = [
    ["queued", { state: "queued" }, null, ["queued", "working", "Done", 1_000]],
    ["preparing", { state: "preparing" }, null, ["working", "working", "Done", 1_000]],
    ["starting", { state: "starting" }, null, ["working", "working", "Done", 1_000]],
    ["working", { state: "working" }, null, ["working", "working", "Thinking", 1_000]],
    ["waiting for approval", { state: "waiting_for_approval" }, null, ["working", "working", "Done", 1_000]],
    ["idle, changes wait", { state: "idle" }, "open", ["ready-for-review", "needs", "1 file", 3_000]],
    [
      "idle, nothing waits",
      { state: "idle" },
      null,
      ["no-changes", "finished", "Finished without changing files", 2_000],
    ],
    ["idle, kept", { state: "idle" }, "approved", ["kept", "finished", "1 file", 2_000]],
    ["idle, partly kept", { state: "idle" }, "partly_approved", ["ready-for-review", "needs", "1 file", 3_000]],
    ["idle, discarded", { state: "idle" }, "rejected", ["discarded", "finished", "1 file", 2_000]],
    ["idle, pull request", { state: "idle" }, "published", ["ready-for-review", "finished", "1 file", 2_000]],
    ["stopped", { state: "stopped" }, null, ["stopped", "finished", "Stopped before it finished", 2_000]],
    ["failed", { state: "failed", message: "signed out" }, null, ["failed", "needs", "signed out", 2_000]],
  ];
  it.each(rows)("%s", (_name, status, state, expected) => {
    const s = session("a", status);
    const reviews = new Map(state ? [["a", review("a", state)]] : []);
    const [c] = cards(facts({ sessions: [s], reviews }));
    // Finished cards carry `since` too: only Needs you and Working show it.
    expect(brief(c as Card).slice(0, 3)).toEqual(expected.slice(0, 3));
    if (c?.column !== "finished") expect(c?.since).toBe(expected[3]);
  });
});

describe("everything that can need the person (inventory 2.3)", () => {
  it("a tool call, a push and a key to allow: Wants approval, with the call and since when it was asked", () => {
    const s = session("a", { state: "waiting_for_approval" });
    const [c] = cards(facts({ sessions: [s], approvals: [request("q1", "a")] }));
    expect(brief(c as Card)).toEqual(["wants-approval", "needs", "Run cargo test", 4_000]);
    const push = { ...request("q2", "a"), title: "Push to origin/ovra/fix" };
    expect(cards(facts({ sessions: [s], approvals: [push] }))[0]?.line).toBe("Push to origin/ovra/fix");
  });

  it("a part's question on the task board: Asks you, with the question", () => {
    const head = session("c", { state: "idle" });
    const part = session("w", { state: "working" });
    const question: BoardEntry = {
      id: "e1",
      author: { kind: "worker", name: "docs" },
      body: { kind: "question", to: { kind: "person" }, text: "Keep the old flag?" },
      at_ms: 5_000,
    } as BoardEntry;
    const roles = new Map<SessionId, SessionRole>([
      ["c", { kind: "coordinator", task: "t1" }],
      ["w", worker("t1", "c", "docs")],
    ]);
    const [c] = cards(facts({ sessions: [head, part], roles, questions: (t) => (t === "t1" ? [question] : []) }));
    expect(brief(c as Card)).toEqual(["asks-you", "needs", "Keep the old flag?", 5_000]);
  });

  it("a plan to approve: Asks you", () => {
    const s = session("a", { state: "idle" }, { planning: true });
    expect(brief(cards(facts({ sessions: [s] }))[0] as Card)).toEqual([
      "asks-you",
      "needs",
      "Its plan is ready for you to approve",
      2_000,
    ]);
  });

  it("a failed check: Check failed, with what failed", () => {
    const s = session("a", { state: "idle" });
    const item = review("a", "open", { check: { state: "failed", command: "cargo test", detail: "2 tests failed" } });
    const [c] = cards(facts({ sessions: [s], reviews: new Map([["a", item]]) }));
    expect(brief(c as Card)).toEqual(["check-failed", "needs", "Check failed: 2 tests failed", 3_000]);
  });

  it("a worker's failed setup: the task waits for the person", () => {
    const head = session("c", { state: "idle" });
    const part = session("w", { state: "preparing" });
    const roles = new Map<SessionId, SessionRole>([
      ["c", { kind: "coordinator", task: "t1" }],
      ["w", worker("t1", "c", "docs")],
    ]);
    const [c] = cards(
      facts({
        sessions: [head, part],
        roles,
        setupFailed: (id) => id === "w",
        label: (id) => (id === "w" ? "Setup failed at npm ci" : "Agents are on it"),
      }),
    );
    expect(brief(c as Card).slice(0, 3)).toEqual(["setup-failed", "needs", "Setup failed at npm ci"]);
    // The part says it too, so its row unfolds in the warm group.
    expect(c?.parts).toEqual([{ id: "w", name: "docs", word: "setup-failed" }]);
  });

  it("an approval wins over a review, and a failure over a review", () => {
    const s = session("a", { state: "waiting_for_approval" });
    const reviews = new Map([["a", review("a", "open")]]);
    expect(cards(facts({ sessions: [s], reviews, approvals: [request("q", "a")] }))[0]?.word).toBe("wants-approval");
  });
});

describe("tasks with parts", () => {
  const roles = new Map<SessionId, SessionRole>([
    ["c", { kind: "coordinator", task: "t1" }],
    ["w1", worker("t1", "c", "api")],
    ["w2", worker("t1", "c", "web")],
  ]);

  it("a Coordinator's workers are parts of its card, each with its own word", () => {
    const list = [
      session("c", { state: "idle" }, { title: "Add CSV export" }),
      session("w1", { state: "working" }),
      // A part its Coordinator gave a title is named by it.
      session("w2", { state: "idle" }, { title: "Web page", named: true }),
    ];
    const reviews = new Map([["w2", review("w2", "approved")]]);
    const all = cards(facts({ sessions: list, roles, reviews, label: () => "Agents are on it" }));
    expect(all).toHaveLength(1);
    expect(all[0]?.title).toBe("Add CSV export");
    expect(all[0]?.parts).toEqual([
      { id: "w1", name: "api", word: "working" },
      { id: "w2", name: "Web page", word: "kept" },
    ]);
    // Idle itself, it works while a part works.
    expect(brief(all[0] as Card).slice(0, 3)).toEqual(["working", "working", "Agents are on it"]);
  });

  it("a part's approval puts the whole task in Needs you", () => {
    const list = [session("c", { state: "idle" }), session("w1", { state: "waiting_for_approval" })];
    const [c] = cards(facts({ sessions: list, roles, approvals: [request("q", "w1")] }));
    expect([c?.word, c?.column, c?.parts[0]?.word]).toEqual(["wants-approval", "needs", "wants-approval"]);
  });

  it("parts that wait for review: Ready for review, counted", () => {
    const list = [session("c", { state: "idle" }), session("w1", { state: "idle" }), session("w2", { state: "idle" })];
    const reviews = new Map([
      ["w1", review("w1", "open")],
      ["w2", review("w2", "open")],
    ]);
    expect(brief(cards(facts({ sessions: list, roles, reviews }))[0] as Card)).toEqual([
      "ready-for-review",
      "needs",
      "2 agents to review",
      3_000,
    ]);
  });

  it("a part ready while another still works: the task is Working, the ready part says so", () => {
    const list = [
      session("c", { state: "idle" }),
      session("w1", { state: "idle" }),
      session("w2", { state: "working" }),
    ];
    const reviews = new Map([["w1", review("w1", "open")]]);
    const [c] = cards(facts({ sessions: list, roles, reviews, label: () => "Agents are on it" }));
    expect([c?.word, c?.column, c?.parts.map((p) => p.word)]).toEqual([
      "working",
      "working",
      ["ready-for-review", "working"],
    ]);
  });

  it("a part that asked for review without changing anything says Nothing to review, as the report does", () => {
    const list = [session("c", { state: "idle" }), session("w1", { state: "idle" })];
    const reviews = new Map([["w1", review("w1", "open", { files: [] })]]);
    const [c] = cards(facts({ sessions: list, roles, reviews }));
    expect([c?.word, c?.column, c?.parts[0]?.word]).toEqual(["no-changes", "finished", "no-changes"]);
  });

  it("attempts at one prompt are parts of the first one's card", () => {
    const attempts = new Map<SessionId, SessionRole>([
      ["a1", worker("t1", null, "agent", { attempt: { first: "t1", number: 1 } })],
      ["a2", worker("t2", null, "agent", { attempt: { first: "t1", number: 2 } })],
    ]);
    const all = cards(
      facts({ sessions: [session("a1", { state: "working" }), session("a2", { state: "working" })], roles: attempts }),
    );
    expect(all.map((c) => [c.id, c.parts.map((p) => p.name)])).toEqual([["a1", ["Attempt 1", "Attempt 2"]]]);
  });
});

it("a working card says what its agent does now, and a schedule's run is named by the schedule", () => {
  const s = session(
    "a",
    { state: "working" },
    { schedule: "Nightly deps", activity: { name: "Edit", call: { kind: "edit", paths: ["src/a.rs"] } } },
  );
  const [c] = cards(facts({ sessions: [s] }));
  expect([c?.title, c?.line]).toEqual(["Scheduled · Nightly deps", "Editing src/a.rs"]);
});

it("a card whose agent's turn ended says what its ring waits for, and a watch alone ends the work", () => {
  const job = { id: "ovra-run-3", description: "Build the after export", kind: "command" as const, started_ms: 7 };
  const watch = { id: "w1", description: "Export done", kind: "watch" as const, started_ms: 5 };
  const [c] = cards(facts({ sessions: [session("a", { state: "idle" }, { background: [watch, job] })] }));
  expect([c?.word, c?.line, c?.since]).toEqual(["background", 'Waiting for "Build the after export"', 7]);
  const [w] = cards(facts({ sessions: [session("a", { state: "idle" }, { background: [watch] })] }));
  expect(w?.column).toBe("finished");
});

it("a task whose plan hit its usage limit works on: Waits for your plan, until when", () => {
  const resets = new Date(2026, 11, 2, 18, 40).getTime();
  const s = session("a", { state: "idle" }, { plan_wait_ms: resets });
  const [c] = cards(facts({ sessions: [s] }));
  expect([c?.word, c?.column, c?.since]).toEqual(["waits-for-plan", "working", resets]);
  expect(sinceText(c as Card, new Date(2026, 11, 2, 15, 0).getTime())).toBe("until 18:40");
});

it("a turn the busy service failed works on: Tries again soon, until when", () => {
  const at = new Date(2026, 11, 2, 18, 40).getTime();
  const s = session("a", { state: "idle" }, { plan_wait_ms: at, wait_retry: true });
  const [c] = cards(facts({ sessions: [s] }));
  expect([c?.word, c?.column, c?.since]).toEqual(["tries-again", "working", at]);
  expect(c?.line).toBe("The service was busy, so its last turn stopped. It tries again by itself.");
});

it("a task that follows another names it and says what it waits for", () => {
  const roles = new Map<SessionId, SessionRole>([
    ["a", worker("t1", null, "agent")],
    ["b", worker("t2", null, "agent", { after: { first: "a", start: "after_keep", state: "waits" } })],
    ["c", worker("t3", null, "agent", { after: { first: "a", start: "on_top", state: null } })],
  ]);
  const sessions = [
    session("a", { state: "idle" }),
    session("b", { state: "queued" }),
    session("c", { state: "idle" }),
  ];
  const all = cards(facts({ sessions, roles }));
  expect(all.map((c) => [c.id, c.follows, c.after])).toEqual([
    ["a", null, null],
    ["b", "a", "Starts after Keep"],
    ["c", "a", null],
  ]);
});

it("a task across repositories names them", () => {
  const s = session("a", { state: "idle" });
  const reviews = new Map([["a", review("a", "open", { task_repos: ["p1", "p2"] })]]);
  expect(cards(facts({ sessions: [s], reviews }))[0]?.repos).toEqual(["p1", "p2"]);
});

it("counts agents up to the limit, never past it", () => {
  const capacity = { working: 3, limit: 3, queued: 2, research_working: 0, research_limit: 2, waiting: [] };
  expect(agentsLine(capacity)).toBe("3 of 3 agents");
  expect(agentsLine({ ...capacity, working: 5 })).toBe("3 of 3 agents");
});

it("words since when a card waits or works, and where a settled card goes", () => {
  const base: Card = {
    id: "a",
    title: "a",
    word: "wants-approval",
    needs: "approval",
    line: "",
    since: 0,
    parts: [],
    repos: [],
    column: "needs",
    follows: null,
    after: null,
  };
  expect(sinceText(base, 9 * 60_000 + 5_000)).toBe("");
  expect(sinceText(base, 125 * 60_000)).toBe("waiting 2 h");
  expect(sinceText({ ...base, column: "working", word: "working" }, 65 * 60_000)).toBe("1 h");
  expect(sinceText({ ...base, column: "working", word: "queued" }, 65 * 60_000)).toBe("");
  expect(sinceText({ ...base, column: "finished", word: "kept" }, 120 * 60_000)).toBe("");
  expect(duration(0, 10_000)).toBe("under 1 min");
  expect(settledLine({ ...base, column: "working", word: "working" }, "needs")).toBe(
    "Answered · moves to Working when you leave",
  );
  expect(settledLine({ ...base, column: "finished", word: "kept" }, "needs")).toBe(
    "Kept · moves to Finished when you leave",
  );
  expect(settledLine(base, "working")).toBe("Waits for you · moves to Needs you when you leave");
  expect(settledLine({ ...base, column: "working", word: "working" }, "finished")).toBe(
    "Resumed · moves to Working when you leave",
  );
});

it("takes what waits from the one list where it is given, so the card and the count agree", () => {
  const s = session("a", { state: "idle" });
  const reviews = new Map([["a", review("a", "open")]]);
  expect(cards(facts({ sessions: [s], reviews, waits: () => null }))[0]?.column).toBe("finished");
  const [c] = cards(facts({ sessions: [s], waits: () => "failed", label: () => "Failed: signed out" }));
  expect([c?.word, c?.column, c?.line]).toEqual(["failed", "needs", "Failed: signed out"]);
});

describe("the lead's plan", () => {
  const plan: Step[] = [
    { text: "Check the sign-in", state: "done" },
    { text: "Fix the button", state: "now" },
    { text: "Test it all", state: "next" },
  ];

  it("a task with steps says how many are done of all; one without says nothing", () => {
    const head = session("c", { state: "working" });
    const lead = (steps?: Step[]) =>
      new Map<SessionId, SessionRole>([["c", { kind: "coordinator", task: "t1", ...(steps ? { steps } : {}) }]]);
    expect(cards(facts({ sessions: [head], roles: lead(plan) }))[0]?.steps).toBe("1/3");
    expect(cards(facts({ sessions: [head], roles: lead() }))[0]?.steps).toBeUndefined();
  });

  it("every step done says all of them, and so does a task that is over", () => {
    expect(stepsDone(plan.map((s) => ({ ...s, state: "done" as const })))).toBe("3/3");
    expect(stepsDone(plan, true)).toBe("3/3");
    const kept = session("c", { state: "idle" });
    const roles = new Map<SessionId, SessionRole>([["c", { kind: "coordinator", task: "t1", steps: plan }]]);
    const reviews = new Map([["c", review("c", "approved")]]);
    expect(cards(facts({ sessions: [kept], roles, reviews }))[0]?.steps).toBe("3/3");
  });
});
