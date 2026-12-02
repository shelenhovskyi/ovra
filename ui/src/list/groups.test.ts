import { expect, it } from "vitest";
import type { Card } from "../home/cards";
import type { Word } from "../kit/status";
import { arrange, keepSame, nest, partRows, placeOf, toEarlier, waits } from "./groups";

const HOUR = 3_600_000;

function card(id: string, patch: Partial<Card> = {}): Card {
  return {
    id,
    title: id,
    word: "working",
    needs: null,
    line: "",
    since: null,
    parts: [],
    repos: [],
    column: "working",
    full: false,
    follows: null,
    after: null,
    ...patch,
  };
}

it("puts waiting tasks first in the needs list's order and keeps the rest as they came", () => {
  const cards = [
    card("a"),
    card("b", { needs: "review", word: "ready-for-review", column: "needs" }),
    card("c", { needs: "approval", word: "wants-approval", column: "needs" }),
    card("d"),
  ];
  expect(arrange(cards, null)).toEqual({ needs: ["c", "b"], other: ["a", "d"] });
});

it("moves no known row while held; new tasks join their group's end; gone ones leave", () => {
  const held = { needs: ["c", "b"], other: ["a", "d"] };
  const cards = [
    card("a", { needs: "question", word: "asks-you", column: "needs" }),
    card("b"),
    card("c", { needs: "approval", word: "wants-approval", column: "needs" }),
    card("e", { needs: "failed", word: "check-failed", column: "needs" }),
    card("f"),
  ];
  expect(arrange(cards, held)).toEqual({ needs: ["c", "b", "e"], other: ["a", "f"] });
  // Let go, every task goes to its true group.
  expect(arrange(cards, null)).toEqual({ needs: ["c", "a", "e"], other: ["b", "f"] });
});

it("leaves the open task where it was drawn once decided, until the person leaves it", () => {
  const drawn = { needs: ["b", "c"], other: ["a"] };
  const open = placeOf(drawn, "b");
  expect(open).toEqual({ id: "b", group: "needs", at: 0 });
  expect(placeOf(drawn, "x")).toBeNull();
  // "b" was kept: it no longer waits, but stays first under Needs you while open.
  const cards = [
    card("a"),
    card("b", { word: "kept", column: "finished" }),
    card("c", { needs: "review", word: "ready-for-review", column: "needs" }),
  ];
  expect(arrange(cards, null, open)).toEqual({ needs: ["b", "c"], other: ["a"] });
  // Left, it goes to its true group.
  expect(arrange(cards, null)).toEqual({ needs: ["c"], other: ["a", "b"] });
  // A task that is gone is not brought back.
  expect(arrange([card("a")], null, open)).toEqual({ needs: [], other: ["a"] });
});

it("folds parts unless the task is open; a waiting part always shows", () => {
  const parts = [
    { id: "p1", name: "API", word: "ready-for-review" as const },
    { id: "p2", name: "Web", word: "working" as const },
    { id: "p3", name: "Docs", word: "queued" as const },
    { id: "p4", name: "Site", word: "setup-failed" as const },
  ];
  const task = card("t", { parts });
  expect(partRows(task, "coordinator")).toEqual([
    { kind: "part", id: "p1", name: "API", word: "ready-for-review", needs: true },
    { kind: "part", id: "p4", name: "Site", word: "setup-failed", needs: true },
    // The folded parts' row spins while one of them works.
    { kind: "more", id: "t", count: 2, word: "working" },
  ]);
  expect(partRows(task, "p2").map((r) => r.id)).toEqual(["p1", "p2", "p3", "p4"]);
  expect(partRows(task, "t")).toHaveLength(4);
  expect(partRows(card("u", { parts: [parts[1] as Card["parts"][number]] }), "coordinator")).toEqual([
    { kind: "more", id: "u", count: 1, word: "working" },
  ]);
  // Parts that are all just ready read once, as one line; the rest still fold under "N more parts".
  const ready = (id: string, name: string) => ({ id, name, word: "ready-for-review" as const });
  expect(
    partRows(
      card("r", { parts: [ready("a", "docs"), ready("b", "tests"), parts[1] as Card["parts"][number]] }),
      "coordinator",
    ),
  ).toEqual([
    { kind: "ready", id: "r", count: 2 },
    { kind: "more", id: "r", count: 1, word: "working" },
  ]);
  // Only queued or finished parts folded: their row is still, or shows them done.
  const only = (word: Word) => partRows(card("q", { parts: [{ id: "x", name: "X", word }] }), "coordinator");
  expect(only("queued")).toEqual([{ kind: "more", id: "q", count: 1, word: "queued" }]);
  expect(only("no-changes")).toEqual([{ kind: "more", id: "q", count: 1, word: "no-changes" }]);
  expect(waits(card("w", { word: "asks-you" }))).toBe(true);
  expect(waits(card("w", { word: "kept" }))).toBe(false);
});

it("sends kept and discarded tasks older than the set hours to Earlier, never a stopped one", () => {
  const now = 100 * HOUR;
  const cards = [
    card("old-kept", { word: "kept", column: "finished" }),
    card("new-kept", { word: "kept", column: "finished" }),
    card("old-discarded", { word: "discarded", column: "finished" }),
    card("old-stopped", { word: "stopped", column: "finished" }),
    card("working"),
  ];
  const at = (id: string) => (id.startsWith("old") || id === "working" ? now - 30 * HOUR : now - HOUR);
  expect(toEarlier(cards, at, 24, now).sort()).toEqual(["old-discarded", "old-kept"]);
  expect(toEarlier(cards, at, 0, now)).toEqual([]);
});

it("keeps the card drawn before when nothing on it changed, so only changed rows update", () => {
  const before = [card("a", { parts: [{ id: "a1", name: "Part", word: "working" }] }), card("b")];
  const drawn = new Map(before.map((c) => [c.id, c]));
  const next = keepSame(drawn, [
    card("a", { parts: [{ id: "a1", name: "Part", word: "working" }] }),
    card("b", { line: "Running the tests" }),
    card("c"),
  ]);
  expect(next[0]).toBe(before[0]);
  expect(next[1]).not.toBe(before[1]);
  expect(next[1]?.line).toBe("Running the tests");
  expect(next[2]?.id).toBe("c");
  expect(keepSame(drawn, [card("a", { parts: [{ id: "a1", name: "Part", word: "kept" }] })])[0]).not.toBe(before[0]);
});

it("puts a task that follows another right under it, in that task's group", () => {
  const follows = new Map([
    ["c", "a"],
    ["e", "a"],
    ["d", "z"],
  ]);
  const of = (id: string) => follows.get(id) ?? null;
  expect(nest({ needs: ["a"], other: ["b", "c", "d", "e"] }, of)).toEqual({
    needs: ["a", "c", "e"],
    other: ["b", "d"],
    under: new Set(["c", "e"]),
  });
});

it("keeps a follower that needs the person in Needs you", () => {
  const of = (id: string) => (id === "c" ? "a" : null);
  expect(nest({ needs: ["c"], other: ["a", "b"] }, of)).toEqual({
    needs: ["c"],
    other: ["a", "b"],
    under: new Set(),
  });
});
