import { expect, it } from "vitest";
import type { BoardEntry, PermissionRequest, Project, ReviewItem, SessionInfo, Task } from "../lib/protocol";
import { groupTasks, phoneNeeds, phoneTasks, type TaskSource, taskOf } from "./tasks";

const session = (id: string, state: SessionInfo["status"]["state"], project = "p1"): SessionInfo =>
  ({
    id,
    project,
    status: state === "failed" ? { state, message: "no space left" } : { state },
    title: `Title ${id}`,
  }) as SessionInfo;

const project = (id: string): Project => ({ id, name: `name-${id}` }) as Project;

const task = (id: string, coordinator: string | null, workers: string[]): Task =>
  ({ id, project: "p1", coordinator, workers: workers.map((s) => ({ session: s, name: `worker ${s}` })) }) as Task;

const review = (on: string, state: ReviewItem["state"] = "open"): ReviewItem =>
  ({
    id: `r-${on}`,
    session: on,
    project: "p1",
    state,
    summary: null,
    git_changes: [],
    files: [
      { path: "a", additions: 2, deletions: 1 },
      { path: "b", additions: 1, deletions: 0 },
    ],
  }) as unknown as ReviewItem;

const ask = (on: string): PermissionRequest => ({
  id: `q-${on}`,
  session: on,
  project: "p1",
  tool: "Bash",
  input: { command: "ls -la" },
  call: { kind: "execute", command: "ls -la" },
  title: null,
});

const source = (parts: Partial<TaskSource>): TaskSource => ({
  sessions: [],
  tasks: [],
  reviews: [],
  projects: [project("p1")],
  approvals: { pending: [] },
  ...parts,
});

it("shows a task with workers as one row, led by its coordinator, that needs you when a worker asks", () => {
  const src = source({
    sessions: [session("c", "idle"), session("w1", "working"), session("w2", "waiting_for_approval")],
    tasks: [task("t", "c", ["w1", "w2"])],
    approvals: { pending: [ask("w2")] },
  });
  const rows = phoneTasks(src);
  expect(rows.map((r) => [r.lead, r.word, r.needs, r.note, r.code])).toEqual([
    ["c", "wants-approval", "approval", "Run ls -la", "ls -la"],
  ]);
  expect(rows[0]?.sessions).toEqual(["c", "w1", "w2"]);
  // A worker opened from its task stands alone.
  expect(taskOf(src, "w1")).toMatchObject({ lead: "w1", sessions: ["w1"], word: "working", needs: null });
});

it("says how many of a task's agents work, and what a lone agent does", () => {
  const src = source({
    sessions: [
      session("c", "idle"),
      session("w1", "working"),
      session("w2", "idle"),
      session("solo", "queued"),
      session("lone", "working"),
    ],
    tasks: [task("t", "c", ["w1", "w2"])],
  });
  // A coordinator that waits for its workers works while one of them does;
  // a lone working agent's word says it all, never "Working · Working".
  expect(phoneTasks(src).map((r) => [r.lead, r.word, r.note])).toEqual([
    ["c", "working", "1 of 3 working"],
    ["solo", "queued", "Waiting for a free slot"],
    ["lone", "working", ""],
  ]);
});

it("counts changes to review as needing you, with their size, and finishes kept or failed work", () => {
  const src = source({
    sessions: [session("w", "idle"), session("kept", "idle"), session("broke", "failed", "p2")],
    tasks: [task("solo", null, ["w"])],
    reviews: [review("w"), review("kept", "approved")],
    projects: [project("p1"), project("p2")],
  });
  const groups = groupTasks(phoneTasks(src));
  // A failed task waits for the person too: the phone counts what the computer counts.
  expect(groups.needs.map((r) => [r.lead, r.word, r.note])).toEqual([
    ["w", "ready-for-review", "+3 −1 · 2 files"],
    ["broke", "failed", "Failed: no space left"],
  ]);
  expect(groups.finished.map((r) => [r.lead, r.word, r.note])).toEqual([["kept", "kept", ""]]);
  expect(phoneNeeds(src).map((n) => n.kind)).toEqual(["failed", "review"]);
  expect(groups.working).toEqual([]);
});

it("leaves out the sessions a panel starts to read its answer, as the desktop does", () => {
  const helper = { ...session("explain", "stopped"), mode: "research", no_web: true } as SessionInfo;
  const research = { ...session("look", "idle"), mode: "research" } as SessionInfo;
  const rows = phoneTasks(source({ sessions: [helper, research, session("s", "working")] }));
  expect(rows.map((r) => r.lead)).toEqual(["look", "s"]);
});

it("lists a task whose agents asked the person questions under needs you, with how many", () => {
  const question: BoardEntry = {
    id: "b1",
    author: { kind: "coordinator" },
    body: {
      kind: "question",
      to: { kind: "person" },
      text: "Keep the flag?",
      options: ["Keep", "Drop"],
      recommended: 1,
    },
  };
  const src = source({
    sessions: [session("c", "idle"), session("w1", "working")],
    tasks: [task("t", "c", ["w1"])],
    questions: new Map([["t", [question]]]),
  });
  const [row] = phoneTasks(src);
  expect([row?.kind, row?.needs, row?.note, row?.questions]).toEqual([
    "needs-you",
    "question",
    "1 question",
    [question],
  ]);
  expect(groupTasks(phoneTasks(src)).needs.map((r) => r.lead)).toEqual(["c"]);
});

it("counts the lead's plan steps done, and every step once the work is over", () => {
  const steps = [
    { text: "a", state: "done" as const },
    { text: "b", state: "now" as const },
    { text: "c", state: "next" as const },
  ];
  const planned = { ...task("t", "c", []), steps };
  expect(phoneTasks(source({ sessions: [session("c", "working")], tasks: [planned] }))[0]?.steps).toBe("1/3");
  expect(phoneTasks(source({ sessions: [session("c", "working")], tasks: [task("t", "c", [])] }))[0]?.steps).toBe("");
});
