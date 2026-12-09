import { expect, it } from "vitest";
import type { CoordinatorEntry } from "../lib/protocol";
import { awayBlock, inAway, loadSeen, saveSeen, seenNow, sinceLeft } from "./away";
import type { PhoneTask } from "./tasks";

const task = (lead: string, word: PhoneTask["word"]) => ({ lead, word }) as PhoneTask;

it("names what turned ready, failed or ended while the phone was away, and nothing when nothing did", () => {
  const before = [task("a", "working"), task("b", "working"), task("c", "kept")];
  const seen = seenNow(before, 0);
  expect(sinceLeft(seen, before, 60_000)).toBeNull();
  const after = [task("a", "ready-for-review"), task("b", "working"), task("c", "kept"), task("d", "failed")];
  expect(sinceLeft(seen, after, 26 * 60_000)).toBe("Since you left (26 min): 1 ready, 1 failed, 1 working");
  expect(sinceLeft(seen, after, 3 * 3_600_000)).toBe("Since you left (3 h): 1 ready, 1 failed, 1 working");
  expect(sinceLeft(seen, [...after, task("e", "stopped")], 60_000)).toBe(
    "Since you left (1 min): 1 ready, 1 failed, 1 ended, 1 working",
  );
  expect(sinceLeft(null, after, 0)).toBeNull();
});

it("keeps what was seen between visits and ignores what it cannot read", () => {
  const box = new Map<string, string>();
  const storage = { getItem: (k: string) => box.get(k) ?? null, setItem: (k: string, v: string) => void box.set(k, v) };
  expect(loadSeen(storage)).toBeNull();
  saveSeen({ at: 5, ready: ["a"], over: [] }, storage);
  expect(loadSeen(storage)).toEqual({ at: 5, ready: ["a"], over: [] });
  box.set("ovra.phone.seen", "{");
  expect(loadSeen(storage)).toBeNull();
});

it("sums the tasks a Coordinator's reports name while the phone was away, as the computer does", () => {
  const failed = { state: "failed", message: "boom", retried: false } as const;
  const entries: CoordinatorEntry[] = [
    { id: 1, at_ms: 0, kind: "you", text: "Fix the build" },
    { id: 2, at_ms: 20 * 60_000, kind: "report", items: [{ task: "t1", session: "s1", outcome: failed }] },
    { id: 3, at_ms: 50 * 60_000, kind: "report", items: [{ task: "t2", session: "s2", outcome: { state: "done" } }] },
  ];
  const seen = { at: 10 * 60_000, ready: [], over: [] };
  const block = awayBlock(entries, seen, 40 * 60_000);
  expect(block).toMatchObject({ words: "30 min", before: 2 });
  expect(block?.done.map((i) => i.session)).toEqual(["s1"]);
  // Said once, there: the report written meanwhile goes; the one after the phone came back stays.
  expect(entries.map((e) => inAway(e, block))).toEqual([false, true, false]);
  // A short break, or nothing done meanwhile: no block.
  expect(awayBlock(entries, seen, 15 * 60_000)).toBeNull();
  expect(awayBlock(entries, { ...seen, at: 55 * 60_000 }, 90 * 60_000)).toBeNull();
});
