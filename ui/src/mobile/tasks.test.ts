import { expect, it } from "vitest";
import type { PermissionRequest, Project, ReviewItem, SessionInfo, Task } from "../lib/protocol";
import { groupTasks, phoneTasks, type TaskSource, taskOf } from "./tasks";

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
  expect(rows.map((r) => [r.lead, r.kind, r.note, r.code])).toEqual([["c", "needs-you", "Run ls -la", "ls -la"]]);
  expect(rows[0]?.sessions).toEqual(["c", "w1", "w2"]);
  // A worker opened from its task stands alone.
  expect(taskOf(src, "w1")).toMatchObject({ lead: "w1", sessions: ["w1"], kind: "working" });
});

it("says how many of a task's agents work, and what a lone agent does", () => {
  const src = source({
    sessions: [session("c", "idle"), session("w1", "working"), session("w2", "idle"), session("solo", "queued")],
    tasks: [task("t", "c", ["w1", "w2"])],
  });
  expect(phoneTasks(src).map((r) => [r.lead, r.kind, r.note])).toEqual([
    ["c", "working", "1 of 3 working"],
    ["solo", "working", "Waiting for a free slot"],
  ]);
  // Waiting for a free slot has not begun: its glyph stands still.
  expect(phoneTasks(src).map((r) => r.still)).toEqual([false, true]);
});

it("marks open changes ready, with their size, and keeps kept or failed work apart", () => {
  const src = source({
    sessions: [session("w", "idle"), session("kept", "idle"), session("broke", "failed", "p2")],
    tasks: [task("solo", null, ["w"])],
    reviews: [review("w"), review("kept", "approved")],
    projects: [project("p1"), project("p2")],
  });
  const groups = groupTasks(phoneTasks(src));
  expect(groups.ready.map((r) => [r.lead, r.note])).toEqual([["w", "+3 −1 · 2 files · name-p1"]]);
  expect(groups.done.map((r) => [r.lead, r.kind, r.note])).toEqual([
    ["kept", "done", "Done · name-p1"],
    ["broke", "failed", "Failed: no space left · name-p2"],
  ]);
  expect(groups.needs).toEqual([]);
  expect(groups.working).toEqual([]);
});

it("leaves out the sessions a panel starts to read its answer, as the desktop does", () => {
  const helper = { ...session("explain", "stopped"), mode: "research", no_web: true } as SessionInfo;
  const research = { ...session("look", "idle"), mode: "research" } as SessionInfo;
  const rows = phoneTasks(source({ sessions: [helper, research, session("s", "working")] }));
  expect(rows.map((r) => r.lead)).toEqual(["look", "s"]);
});
