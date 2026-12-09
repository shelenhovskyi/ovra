import { expect, it } from "vitest";
import { branchOf } from "./branch";

const parts = [
  { id: "a", name: "Docs", word: "working" as const },
  { id: "b", name: "Tests", word: "ready-for-review" as const },
  { id: "c", name: "Lint", word: "kept" as const },
  { id: "d", name: "Icons", word: "asks-you" as const },
];
const waits = (id: string) => id === "b" || id === "d";

it("shows every agent of an unfolded task, waiting ones first and finished ones folded", () => {
  const { live, done } = branchOf(parts, true, waits);
  expect(live.map((p) => p.id)).toEqual(["b", "d", "a"]);
  expect(done.map((p) => p.id)).toEqual(["c"]);
});

it("shows only the agent open under a folded task, even when others wait", () => {
  const { live, done } = branchOf(parts, false, waits);
  expect(live).toEqual([]);
  expect(done).toEqual([]);
  expect(branchOf(parts, false, waits, "a").live.map((p) => p.id)).toEqual(["a"]);
});

it("folds two or more agents in their task's own state into one line; one that asks or failed keeps its row", () => {
  const team = [
    { id: "a", name: "Docs", word: "ready-for-review" as const },
    { id: "b", name: "Tests", word: "ready-for-review" as const },
    { id: "c", name: "Icons", word: "wants-approval" as const },
    { id: "d", name: "Lint", word: "ready-for-review" as const },
  ];
  const all = branchOf(team, true, () => true, null, "ready-for-review");
  expect([all.live.map((p) => p.id), all.alike.map((p) => p.id)]).toEqual([["c"], ["a", "b", "d"]]);
  // The one open in the centre keeps its row.
  expect(branchOf(team, true, () => true, "b", "ready-for-review").alike.map((p) => p.id)).toEqual(["a", "d"]);
  // Only one agent like its task: it keeps its row, a line would save nothing.
  expect(branchOf(team.slice(0, 1), true, () => true, null, "ready-for-review").alike).toEqual([]);
  // Several asking as their task does still show one by one.
  const asking = team.map((p) => ({ ...p, word: "wants-approval" as const }));
  expect(branchOf(asking, true, () => true, null, "wants-approval").alike).toEqual([]);
});
