import { expect, it } from "vitest";
import type { CoordinatorEntry, SessionId, TaskId } from "../lib/protocol";
import { forYouRuns, reasonOf, rowsOfRun } from "./for-you";

const s = (id: string) => id as SessionId;
const answered = (id: number, ...answers: [string, string][]): CoordinatorEntry => ({
  id,
  at_ms: id,
  kind: "answered",
  reply_to: id - 1,
  answers: answers.map(([question, answer]) => ({ task: "t1" as TaskId, session: s("a"), question, answer })),
});
const decided = (id: number): CoordinatorEntry => ({
  id,
  at_ms: id,
  kind: "decided",
  task: "t2" as TaskId,
  session: s("b"),
  question: "Add serde?",
  answer: "Yes",
  rule: "Permissive licenses are fine.",
});
const you = (id: number): CoordinatorEntry => ({ id, at_ms: id, kind: "you", text: "go" });

it("joins answered lines that follow each other into one block, and starts another after any other line", () => {
  const { runs, joined } = forYouRuns([you(1), answered(2, ["Q?", "A"]), decided(3), you(4), decided(5)]);
  expect(Object.fromEntries(runs)).toEqual({ 2: [2, 3], 5: [5] });
  expect([...joined]).toEqual([3]);
});

it("gives a row per answer, with why it was answered in the person's terms", () => {
  const title = (session: SessionId) => (session === "a" ? "Docs" : "Deps");
  const rows = rowsOfRun([answered(2, ["Keep the flag?", "Drop"], ["Rename?", "No"]), decided(3)], title);
  expect(rows.map((r) => [r.title, r.text, r.why === "waited" ? "" : r.answer, reasonOf(r)])).toEqual([
    ["Docs", "Keep the flag?", "Drop", "your words"],
    ["Docs", "Rename?", "No", "your words"],
    ["Deps", "Add serde?", "Yes", "your rule: “Permissive licenses are fine.”"],
  ]);
  expect(new Set(rows.map((r) => r.key)).size).toBe(3);
});
