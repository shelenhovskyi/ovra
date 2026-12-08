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

it("shows only the agents that wait, and the one open, under a folded task", () => {
  const { live, done } = branchOf(parts, false, waits);
  expect(live.map((p) => p.id)).toEqual(["b", "d"]);
  expect(done).toEqual([]);
  expect(branchOf(parts, false, waits, "a").live.map((p) => p.id)).toEqual(["b", "d", "a"]);
});
