import { expect, it } from "vitest";
import type { CoordinatorEntry, SessionId, TaskId } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { apartRuns, hooksUnder, lineAt, type PageInput, PageModel } from "./page-view.svelte";
import type { Answered, Decided } from "./questions";

/** A model over the page's inputs the test changes, as the page's stores change. */
function model(props: Partial<PageInput> = {}) {
  const input = $state<PageInput>({
    project: "p1",
    entries: [],
    waiting: [],
    asked: [],
    decided: [],
    answered: [],
    newAt: null,
    awayBefore: null,
    asking: null,
    away: null,
    named: new Map(),
    titles: () => [],
    ...props,
  });
  return { input, view: new PageModel(() => input) };
}

const you = (id: number, text = `Line ${id}`): CoordinatorEntry => ({ id, at_ms: id * 10, kind: "you", text });
const reply = (id: number): CoordinatorEntry => ({ id, at_ms: id * 10, kind: "reply", reply_to: id - 1, text: "Sure" });
const started = (id: number, session: string): CoordinatorEntry => ({
  id,
  at_ms: id * 10,
  kind: "started",
  reply_to: 1,
  task: `t-${session}` as TaskId,
  session: session as SessionId,
});
const need = (lead: string, since: number | null, what: "tool" | "question" = "tool", key = `${lead}-1`) =>
  ({
    key,
    lead: lead as SessionId,
    session: lead as SessionId,
    task: null,
    since,
    what,
    kind: what,
  }) as unknown as Need;
const lines = (n: number) => Array.from({ length: n }, (_, i) => you(i + 1));

it("finds the line that was last at a time, 0 before them all", () => {
  const entries = [you(1), you(2), you(3)];
  expect(lineAt(entries, 5)).toBe(0);
  expect(lineAt(entries, 25)).toBe(2);
  expect(lineAt(entries, 99)).toBe(3);
});

it("stands a run of Started lines apart only when no words of the Coordinator's own come before it", () => {
  const entries = [you(1), started(2, "a"), started(3, "b"), reply(4), started(5, "c"), you(6), started(7, "d")];
  expect([...apartRuns(entries)]).toEqual([2, 7]);
});

it("hangs the tasks a line of the person's went to under it, and keeps a task that could not go on a line of its own", () => {
  const passed: CoordinatorEntry = {
    id: 3,
    at_ms: 30,
    kind: "forwarded",
    reply_to: 1,
    task: "t-b" as TaskId,
    session: "b" as SessionId,
  };
  const went: CoordinatorEntry = { id: 5, at_ms: 50, kind: "resumed", reply_to: 4, sessions: ["c" as SessionId] };
  const failed: CoordinatorEntry = {
    id: 7,
    at_ms: 70,
    kind: "resumed",
    reply_to: 6,
    sessions: ["d" as SessionId],
    not_resumed: [{ session: "e" as SessionId, reason: "Its copy is gone" }],
  };
  // Line 9 answers a line not drawn (earlier lines hidden): it stays a line of its own.
  const unseen: CoordinatorEntry = {
    id: 9,
    at_ms: 90,
    kind: "started",
    reply_to: 0,
    task: "t-f" as TaskId,
    session: "f" as SessionId,
  };
  const entries = [you(1), started(2, "a"), passed, you(4), went, you(6), failed, started(8, "a"), unseen];
  const { hooks, hooked } = hooksUnder(entries);
  expect(Object.fromEntries(hooks)).toEqual({
    1: [
      { session: "a", verb: "Started" },
      { session: "b", verb: "Passed on to" },
    ],
    4: [{ session: "c", verb: "Continued" }],
  });
  // Line 8 names task a for line 1 again: one hook, and no line of its own either.
  expect([...hooked].sort()).toEqual([2, 3, 5, 8]);
  const { view } = model({ entries });
  expect([...view.hooked].sort()).toEqual([2, 3, 5, 8]);
});

it("puts each task's ask after the line that was last when it began to wait, and keeps it there", () => {
  const { input, view } = model({ entries: [you(1), you(2), you(3)] });
  input.waiting = [{ need: need("a", 25), word: "Asks" }];
  expect([...view.placed.keys()]).toEqual([2]);
  // A later line does not move it.
  input.entries = [...input.entries, you(4)];
  input.waiting = [{ need: need("a", 25), word: "Asks" }];
  expect([...view.placed.keys()]).toEqual([2]);
  // Nobody knows when: after the last line.
  input.waiting = [...input.waiting, { need: need("b", null), word: "Asks" }];
  expect(view.placed.get(4)?.rows.map((r) => r.lead)).toEqual(["b"]);
});

it("keeps a task's questions in one card where its first one was asked", () => {
  const { view } = model({
    entries: [you(1), you(2), you(3)],
    asked: [need("a", 25, "question", "q1"), need("a", 35, "question", "q2"), need("b", 15, "question", "q3")],
  });
  expect(view.placed.get(2)?.asked.map((n) => n.key)).toEqual(["q1", "q2"]);
  expect(view.placed.get(1)?.asked.map((n) => n.key)).toEqual(["q3"]);
});

it("says a row answered here as a quiet line after the line that was last then, until the task waits again", () => {
  const { input, view } = model({ entries: [you(1), you(2)], waiting: [{ need: need("a", 15), word: "Asks" }] });
  view.answered.set("a", { text: "Allowed", review: false, key: "a-1", after: 1 });
  input.waiting = [];
  const row = view.rows[0];
  expect(row && view.isSettled(row)).toBe(true);
  expect(view.quiet.get(1)?.settled).toEqual(["a"]);
  expect(view.placed.size).toBe(0);
  // It waits again for something else: what the answer did goes.
  input.waiting = [{ need: need("a", 15, "tool", "a-2"), word: "Asks" }];
  view.dropStale();
  expect(view.answered.has("a")).toBe(false);
  view.reset();
  expect(view.rows.map((r) => r.lead)).toEqual(["a"]);
});

it("says what was decided where it happened, and an answer where its question was asked", () => {
  const decided = { key: "d", at: 25 } as Decided;
  const answered = { key: "x", at: 35, question: { at_ms: 12 } } as unknown as Answered;
  const old = { key: "old", at: 1 } as Decided;
  const { view } = model({ entries: [you(1), you(2), you(3)], decided: [decided, old], answered: [answered] });
  expect(view.quiet.get(2)?.decided).toEqual([decided]);
  expect(view.quiet.get(1)?.answered).toEqual([answered]);
  // Before the lines shown (a start over hid them): not said here.
  expect([...view.quiet.keys()].sort()).toEqual([1, 2]);
});

it("draws a long conversation's last lines, the ones that must show, older ones on request, per project", () => {
  const { input, view } = model({ entries: lines(64) });
  expect(view.drawnEntries).toHaveLength(15);
  view.drawFromAt(view.fromAt);
  let steps = 0;
  while (view.drawMore("p1")) steps++;
  expect(steps).toBe(3);
  expect(view.drawnEntries[0]?.id).toBe(5);
  view.showEarlier();
  expect(view.fromAt).toBe(0);
  expect(view.waitsAbove).toEqual([0]);
  // The "New" line far up is drawn whatever was drawn before.
  input.project = "p2";
  expect(view.drawing).toBe(false);
  input.newAt = 10;
  expect(view.drawnEntries[0]?.id).toBe(10);
  view.drawFromLine(0);
  expect(view.fromAt).toBe(0);
});

it("puts what waits after a line not drawn first among the drawn lines", () => {
  const { view } = model({ entries: lines(40), waiting: [{ need: need("a", 55), word: "Asks" }] });
  expect(view.fromAt).toBe(25);
  expect(view.waitsAbove).toEqual([5]);
});

it("knows each task's latest report and the tasks lined under a Started line", () => {
  const report = {
    id: 3,
    at_ms: 30,
    kind: "report",
    items: [{ session: "a", task: "t-a", outcome: { state: "done" }, text: "Done" }],
  } as unknown as CoordinatorEntry;
  const { view } = model({ entries: [you(1), started(2, "a"), report] });
  expect(view.lastReport("a")).toBe(30);
  expect(view.lastReport("b")).toBeUndefined();
  expect(view.linedAt(2).has("a")).toBe(true);
});
