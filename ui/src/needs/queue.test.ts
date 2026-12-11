import { describe, expect, it } from "vitest";
import type { BoardEntry, PermissionRequest, ReviewItem, SessionInfo, Task } from "../lib/protocol";
import {
  frozen,
  type Need,
  type NeedsSource,
  needs,
  needsOf,
  next,
  nextPart,
  nextTask,
  perTask,
  waitingTasks,
} from "./queue";

type State = SessionInfo["status"]["state"];

const session = (id: string, state: State = "working", extra: Partial<SessionInfo> = {}): SessionInfo =>
  ({
    id,
    project: "p1",
    status: state === "failed" ? { state, message: "no space left" } : { state },
    title: `Title ${id}`,
    ...extra,
  }) as SessionInfo;

const task = (id: string, coordinator: string | null, workers: string[], setupFailed: string[] = []): Task =>
  ({
    id,
    project: "p1",
    coordinator,
    workers: workers.map((s) => ({
      session: s,
      name: `worker ${s}`,
      setup: setupFailed.includes(s) ? { step: 0, steps: 1, command: "npm ci", log: [], failed: "exit 1" } : null,
    })),
  }) as unknown as Task;

const review = (on: string, ready: number, extra: Partial<ReviewItem> = {}): ReviewItem =>
  ({
    id: `r-${on}`,
    session: on,
    project: "p1",
    state: "open",
    ready_ms: ready,
    git_changes: [],
    files: [{ path: "a", by: "agent" }],
    ...extra,
  }) as unknown as ReviewItem;

const ask = (on: string, asked: number, id = `q-${on}`): PermissionRequest => ({
  id,
  session: on,
  project: "p1",
  tool: "Bash",
  input: { command: "ls" },
  title: null,
  asked_ms: asked,
});

const question = (id: string, at: number): BoardEntry => ({
  id,
  author: { kind: "worker", name: "w" },
  body: { kind: "question", to: { kind: "person" }, text: "Which one?" },
  at_ms: at,
});

const source = (parts: Partial<NeedsSource>): NeedsSource => ({
  sessions: [],
  tasks: [],
  reviews: [],
  approvals: [],
  ...parts,
});

const keys = (list: Need[]) => list.map((n) => n.key);

describe("needs", () => {
  it("walks approvals, questions, failed things and reviews, oldest first in each kind", () => {
    const list = needs(
      source({
        sessions: [
          session("c"),
          session("w1", "waiting_for_approval"),
          session("w2", "preparing"),
          session("s", "idle", { planning: true, status_since_ms: 50 }),
          session("f", "failed", { status_since_ms: 5 }),
          session("r", "idle"),
          session("k", "idle"),
        ],
        tasks: [task("t", "c", ["w1", "w2"], ["w2"])],
        approvals: [ask("w1", 30), ask("s", 10, "q-old")],
        sites: [{ page: "pg", session: "w1", origin: "https://a.test" }],
        questions: new Map([["t", [question("b3", 40)]]]),
        reviews: [
          review("r", 2),
          review("k", 1, { check: { state: "failed", command: "just check" } }),
          // Its task still works (its lead, a question): the check waits for the agent, not the person.
          review("w1", 1, { check: { state: "failed", command: "just check" } }),
        ],
      }),
    );
    expect(keys(list)).toEqual([
      "tool:q-old",
      "tool:q-w1",
      "site:pg:https://a.test",
      "question:t:b3",
      "plan:s",
      "check:r-k",
      "failed:f",
      "setup:w2",
      "review:r-r",
    ]);
    // A part's entry opens its task's sheet.
    expect(list[1]).toMatchObject({ kind: "approval", lead: "c", session: "w1", task: "t", since: 30 });
    expect(list.find((n) => n.key === "question:t:b3")).toMatchObject({ lead: "c", session: "c" });
    // A part's own id gives what waits of that part alone; the lead's gives the task's first.
    expect([needsOf(list, "w2"), needsOf(list, "c")]).toEqual(["failed", "approval"]);
  });

  it("lists setup steps that wait for an Allow as an approval of their part", () => {
    const waits = task("t", "c", ["w1"], ["w1"]);
    const allow = { fingerprint: "f1", commands: ["npm ci"] };
    for (const worker of waits.workers) if (worker.setup) worker.setup = { ...worker.setup, allow };
    const list = needs(source({ sessions: [session("c", "idle"), session("w1", "preparing")], tasks: [waits] }));
    expect(list).toMatchObject([{ key: "setup:w1", kind: "approval", what: "setup", allow: true, lead: "c" }]);
  });

  it("gives a part's question to the person to that part, answered in its task's footer", () => {
    const asked: BoardEntry = { ...question("b47", 5), author: { kind: "worker", name: "worker w2" } };
    const list = needs(
      source({
        sessions: [session("c", "idle"), session("w1", "idle"), session("w2", "idle")],
        tasks: [task("t", "c", ["w1", "w2"])],
        questions: new Map([["t", [asked]]]),
      }),
    );
    expect(list).toMatchObject([{ key: "question:t:b47", lead: "c", session: "c", asker: "w2" }]);
    // The part that asked stands still for the person: its word is the question, not done.
    expect([needsOf(list, "w2"), needsOf(list, "w1"), needsOf(list, "c")]).toEqual(["question", null, "question"]);
  });

  it("leaves out what the person does not see and what does not wait", () => {
    const list = needs(
      source({
        sessions: [
          session("c", "idle"),
          session("w", "failed"),
          session("planning", "working", { planning: true }),
          session("kept", "idle"),
          session("busy", "working"),
          session("next", "queued"),
        ],
        tasks: [task("t", "c", ["w"])],
        // Its session was closed by the person.
        hidden: new Set(["gone"]),
        approvals: [ask("gone", 1)],
        reviews: [
          review("kept", 1, { state: "approved" }),
          review("w", 1, { files: [{ path: "a", by: "outside" }] as ReviewItem["files"] }),
          review("c", 1, { check: { state: "failed", command: "x", stale: true } }),
          // Its agent is still at work: the changes may change again, Keep would be refused.
          review("busy", 1),
          review("next", 1),
        ],
      }),
    );
    // A coordinator's failed part is the coordinator's; a stale failed check is not a failure yet.
    expect(keys(list)).toEqual(["review:r-c"]);
  });

  it("keeps a part's failed check out while its task still works, as its changes: the bar to decide it stands back", () => {
    const failed = review("ready", 1, { check: { state: "failed", command: "just test", detail: "2 tests failed" } });
    const list = (states: Record<string, State>) =>
      keys(
        needs(
          source({
            sessions: Object.entries({ lead: "idle", ready: "idle", other: "idle", ...states }).map(([id, state]) =>
              session(id, state as State),
            ),
            tasks: [task("t", "lead", ["ready", "other"])],
            reviews: [failed],
          }),
        ),
      );
    expect(list({ lead: "working" })).toEqual([]);
    expect(list({ other: "working" })).toEqual([]);
    expect(list({})).toEqual(["check:r-ready"]);
  });

  it("keeps a part's changes out while its lead or another part of the task still works", () => {
    const list = (states: Record<string, State>, approvals: PermissionRequest[] = []) =>
      keys(
        needs(
          source({
            sessions: Object.entries({ lead: "idle", ready: "idle", other: "idle", ...states }).map(([id, state]) =>
              session(id, state as State),
            ),
            tasks: [task("t", "lead", ["ready", "other"])],
            reviews: [review("ready", 1)],
            approvals,
          }),
        ),
      );
    // Another part still runs, or the lead is in a turn: the task is Working, not Ready for review.
    expect(list({ other: "working" })).toEqual([]);
    expect(list({ other: "queued" })).toEqual([]);
    expect(list({ lead: "working" })).toEqual([]);
    // Another part waits for approval: that is what the task needs.
    expect(list({ other: "waiting_for_approval" }, [ask("other", 2)])).toEqual(["tool:q-other"]);
    // All of it done: the changes wait for the person.
    expect(list({})).toEqual(["review:r-ready"]);
    // The lead waits for the person's answer: that is what the task needs, its changes come after.
    const asked = needs(
      source({
        sessions: ["lead", "ready", "other"].map((id) => session(id, "idle")),
        tasks: [task("t", "lead", ["ready", "other"])],
        reviews: [review("ready", 1)],
        questions: new Map([["t", [question("b1", 3)]]]),
      }),
    );
    expect(keys(asked)).toEqual(["question:t:b1"]);
  });

  it("says a signed out session once, before its failure", () => {
    const list = needs(
      source({ sessions: [session("a", "failed")], signedOut: new Map([["a", "Please run /login"]]) }),
    );
    expect(list).toMatchObject([
      { key: "signed-out:a", kind: "failed", what: "signed-out", message: "Please run /login" },
    ]);
  });

  it("counts a pull request whose check failed, and takes the window's time for a request without one", () => {
    const pr = { status: { checks: [{ name: "ci", state: "failed" }] } } as ReviewItem["pull_request"];
    const list = needs(
      source({
        sessions: [session("a"), session("b")],
        approvals: [{ ...ask("a", 0), asked_ms: undefined }],
        arrived: new Map([["q-a", 77]]),
        reviews: [review("b", 3, { state: "published", pull_request: pr })],
      }),
    );
    expect(list.map((n) => [n.key, n.since])).toEqual([
      ["tool:q-a", 77],
      ["pr-check:r-b", 3],
    ]);
    expect(needsOf(list, "b")).toBe("failed");
    expect(needsOf(list, "x")).toBeNull();
  });
});

describe("next", () => {
  it("visits each entry once and then ends, also when new ones arrive on the way", () => {
    const src = source({ sessions: [session("a"), session("b"), session("c")], approvals: [ask("a", 1), ask("b", 2)] });
    const seen = new Set<string>();
    const visit = (list: Need[]) => {
      const n = next(list, seen);
      if (n) seen.add(n.key);
      return n?.key ?? null;
    };
    let list = needs(src);
    expect(visit(list)).toBe("tool:q-a");
    // The first was answered and a new one came.
    list = needs({ ...src, approvals: [ask("b", 2), ask("c", 3)] });
    expect([visit(list), visit(list), visit(list)]).toEqual(["tool:q-b", "tool:q-c", null]);
  });

  it("goes task to task with Mod+J, and part to part inside a task with Alt+J", () => {
    const lead = (key: string, l: string, s: string) => ({ key, lead: l, session: s }) as Need;
    const list = [lead("1", "t1", "t1"), lead("2", "t1", "p1"), lead("3", "t1", "p2"), lead("4", "t2", "t2")];
    // From task t1 on screen, the next task's entry, not t1's other parts.
    expect(nextTask(list, new Set(["1"]), "t1")?.key).toBe("4");
    // Nothing else: back to any entry not seen.
    expect(nextTask(list, new Set(["1", "4"]), "t1")?.key).toBe("2");
    expect(nextTask(list, new Set(), null)?.key).toBe("1");
    // Alt+J: the part after the one on screen, round to the first.
    expect(nextPart(list, "t1", "t1")?.key).toBe("2");
    expect(nextPart(list, "t1", "p2")?.key).toBe("1");
    expect(nextPart(list, "t2", "t2")).toBeNull();
  });
});

describe("frozen", () => {
  it("keeps every row in its place after an answer and adds new ones at the end", () => {
    const src = source({ sessions: [session("a"), session("b"), session("c")], approvals: [ask("a", 1), ask("b", 2)] });
    const opened = needs(src);
    const live = needs({ ...src, approvals: [ask("b", 2), ask("c", 3)] });
    expect(frozen(opened, live).map((r) => [r.need.key, r.settled])).toEqual([
      ["tool:q-a", true],
      ["tool:q-b", false],
      ["tool:q-c", false],
    ]);
  });
});

describe("perTask", () => {
  it("counts and lists each task once, its other entries under its first", () => {
    const src = source({
      sessions: [session("lead"), session("p1"), session("p2"), session("solo")],
      tasks: [task("t1", "lead", ["p1", "p2"])],
      approvals: [ask("p1", 1), ask("solo", 2), ask("p2", 3)],
    });
    const list = needs(src);
    expect(list).toHaveLength(3);
    expect(waitingTasks(list)).toBe(2);
    const rows = perTask(frozen(list, list));
    expect(rows.map((r) => [r.row.need.key, r.more.map((n) => n.key)])).toEqual([
      ["tool:q-p1", ["tool:q-p2"]],
      ["tool:q-solo", []],
    ]);
    // An answered entry leaves its task's row; the task stays while another waits.
    const after = needs({ ...src, approvals: [ask("solo", 2), ask("p2", 3)] });
    expect(perTask(frozen(list, after)).map((r) => [r.row.need.key, r.more.length])).toEqual([
      ["tool:q-p2", 0],
      ["tool:q-solo", 0],
    ]);
  });
});
