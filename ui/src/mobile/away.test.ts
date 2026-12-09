import { expect, it } from "vitest";
import { loadSeen, saveSeen, seenNow, sinceLeft } from "./away";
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
