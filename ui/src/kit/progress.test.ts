import { describe, expect, it } from "vitest";
import { arcShare, parseSteps, stepsWords } from "./progress";

describe("plan progress in the ring", () => {
  it("reads a card's count and nothing else", () => {
    expect(parseSteps("2/5")).toEqual({ done: 2, total: 5 });
    expect(parseSteps(undefined)).toBeNull();
    expect(parseSteps("0/0")).toBeNull();
    expect(parseSteps("6/5")).toBeNull();
  });

  it("keeps a short arc at the start, never closes while steps remain, and leaves a gap when all are done", () => {
    expect(arcShare({ done: 0, total: 5 })).toBe(0.12);
    expect(arcShare({ done: 2, total: 5 })).toBe(0.4);
    expect(arcShare({ done: 49, total: 50 })).toBe(0.94);
    expect(arcShare({ done: 5, total: 5 })).toBe(0.84);
  });

  it("says the count in words", () => {
    expect(stepsWords({ done: 2, total: 5 })).toBe("2 of 5 steps done");
  });
});
