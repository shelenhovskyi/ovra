import { expect, it } from "vitest";
import { agentTitle, branchOf, FOLD_ALIKE_FROM } from "./branch";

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

it("names every agent, and folds those in their task's own state only for a very large team", () => {
  const team = [
    { id: "c", name: "Icons", word: "wants-approval" as const },
    ...Array.from({ length: FOLD_ALIKE_FROM }, (_, i) => ({
      id: `r${i}`,
      name: `Part ${i}`,
      word: "ready-for-review" as const,
    })),
  ];
  const all = branchOf(team, true, () => true, null, "ready-for-review");
  expect([all.live.map((p) => p.id), all.alike.length]).toEqual([["c"], FOLD_ALIKE_FROM]);
  // The one open in the centre keeps its row.
  expect(branchOf(team, true, () => true, "r1", "ready-for-review").alike.map((p) => p.id)).not.toContain("r1");
  // A few agents like their task each keep a named row (owner, 2026-12-10: not "2 agents working").
  const few = branchOf(team.slice(0, FOLD_ALIKE_FROM), true, () => true, null, "ready-for-review");
  expect([few.alike, few.live.length]).toEqual([[], FOLD_ALIKE_FROM]);
  // Several asking as their task does still show one by one.
  const asking = team.map((p) => ({ ...p, word: "wants-approval" as const }));
  expect(branchOf(asking, true, () => true, null, "wants-approval").alike).toEqual([]);
});

it("says in a queued agent's tooltip that it has not started, and why", () => {
  expect(agentTitle({ id: "a", name: "Docs", word: "working" })).toBe("Docs · Working");
  expect(agentTitle({ id: "a", name: "Docs", word: "queued" })).toBe("Docs · Queued, not started yet");
  expect(agentTitle({ id: "a", name: "Docs", word: "queued", why: "The computer is busy." })).toBe(
    "Docs · Queued, not started yet. The computer is busy.",
  );
});
