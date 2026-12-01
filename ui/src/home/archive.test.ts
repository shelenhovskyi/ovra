import { expect, it } from "vitest";
import { due } from "./archive";

const HOUR = 3_600_000;
const now = 100 * HOUR;

it("takes kept or discarded tasks finished longer than the rule, then the oldest beyond the count", () => {
  const finished = [
    { id: "new", at: now - HOUR / 2, decided: true },
    { id: "day", at: now - 25 * HOUR, decided: true },
    { id: "mid", at: now - 2 * HOUR, decided: true },
    { id: "unknown", at: null, decided: true },
    // Stopped: it may be resumed, so its age never takes it.
    { id: "stopped", at: now - 50 * HOUR, decided: false },
  ];
  expect(due(finished, { afterHours: 24, keep: 0 }, now)).toEqual(["day"]);
  // A task with no known time is never taken for its age, but counts as the oldest.
  expect(due(finished, { afterHours: 0, keep: 3 }, now).sort()).toEqual(["stopped", "unknown"]);
  expect(due(finished, { afterHours: 1, keep: 1 }, now).sort()).toEqual(["day", "mid", "stopped", "unknown"]);
  expect(due(finished, { afterHours: 0, keep: 0 }, now)).toEqual([]);
});
