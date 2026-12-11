import { expect, it } from "vitest";
import type { Card } from "../home/cards";
import { arrange, foldDone, keepSame, nest, placeOf, toEarlier, underServed, waits } from "./groups";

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

it("warms a task whose own word waits for the person", () => {
  expect(waits(card("w", { word: "asks-you" }))).toBe(true);
  expect(waits(card("w", { word: "kept" }))).toBe(false);
});

it("sends every finished task that needs nothing to Earlier after the set hours, a failed one once seen", async () => {
  const now = 100 * HOUR;
  const cards = [
    card("old-kept", { word: "kept", column: "finished" }),
    card("new-kept", { word: "kept", column: "finished" }),
    card("old-discarded", { word: "discarded", column: "finished" }),
    card("old-stopped", { word: "stopped", column: "finished" }),
    card("old-none", { word: "no-changes", column: "finished" }),
    card("old-failed", { word: "failed", column: "finished" }),
    card("old-unread", { word: "kept", column: "finished" }),
    card("working"),
  ];
  const at = (id: string) => (id.startsWith("old") || id === "working" ? now - 30 * HOUR : now - HOUR);
  const unread = (id: string) => id === "old-unread" || id === "old-failed";
  expect(toEarlier(cards, at, 24, now, unread).sort()).toEqual([
    "old-discarded",
    "old-kept",
    "old-none",
    "old-stopped",
  ]);
  // The failed one goes once its last reply was seen.
  expect(toEarlier(cards, at, 24, now, (id) => id === "old-unread")).toContain("old-failed");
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

it("folds finished tasks that wait for nothing, not the open one, an anchor, or a failed one", () => {
  const fin = (id: string, word: Card["word"], patch: Partial<Card> = {}) =>
    card(id, { word, column: "finished", ...patch });
  const cards = [
    card("live"),
    fin("kept", "kept"),
    fin("gone", "discarded"),
    fin("none", "no-changes"),
    fin("stop", "stopped"),
    fin("fail", "failed"),
    fin("open", "kept"),
    fin("anchor", "kept"),
    card("next", { follows: "anchor" }),
  ];
  expect(foldDone(cards, "open", null)).toEqual(["kept", "gone", "none", "stop"]);
  // Held: one that finished since stays a row until the person leaves the list.
  expect(foldDone(cards, "open", new Set(["kept", "gone", "none"]))).toEqual(["kept", "gone", "none"]);
  // A finished task with replies not seen stays out until read.
  expect(foldDone(cards, "open", null, (id) => id === "gone")).toEqual(["kept", "none", "stop"]);
  // One alone folds too: finished rows never pile up.
  expect(foldDone([card("live"), fin("kept", "kept")], null, null)).toEqual(["kept"]);
});

it("draws a task an agent started for another project's task as its branch there, and as a task with a from line at home", () => {
  const serves = { project: "ios", task: "t1" };
  const blocks = new Map([
    ["ios", [card("lead"), card("other")]],
    ["backend", [card("check", { serves }), card("own")]],
  ]);
  const tasks: Record<string, string> = { lead: "t1", other: "t2", check: "t9", own: "t8" };
  const gathered = underServed(
    blocks,
    (id) => `${id} app`,
    (id) => tasks[id] ?? null,
  );
  // In its own project it stays a task, saying which task of which project it serves.
  expect(gathered.get("backend")?.map((c) => c.id)).toEqual(["check", "own"]);
  expect(gathered.get("backend")?.[0]?.from).toEqual({ project: "ios app", lead: "lead", title: "lead" });
  // In the served project it is no task row but a branch of the task it serves, marked with where it runs.
  expect(gathered.get("ios")?.map((c) => c.id)).toEqual(["lead", "other"]);
  expect(gathered.get("ios")?.[0]?.parts.at(-1)).toMatchObject({ id: "check", elsewhere: "backend" });
  // Its task's project not open, or its task not drawn: only its own project shows it, with no from line.
  const alone = underServed(
    new Map([["backend", [card("check", { serves })]]]),
    (id) => id,
    () => null,
  );
  expect(alone.get("backend")?.map((c) => [c.id, c.from])).toEqual([["check", undefined]]);
  const gone = underServed(
    blocks,
    (id) => id,
    () => null,
  );
  expect(gone.get("ios")?.[0]?.parts).toEqual([]);
});
