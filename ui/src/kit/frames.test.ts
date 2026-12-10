import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { afterEachFrame } from "./frames";

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "requestAnimationFrame", "cancelAnimationFrame"] });
});
afterEach(() => {
  vi.useRealTimers();
});

it("steps once after each frame until the step says it is done, or until stopped", () => {
  let steps = 0;
  afterEachFrame(() => ++steps < 3);
  expect(steps).toBe(0);
  vi.advanceTimersByTime(100);
  expect(steps).toBe(3);

  let more = 0;
  const stop = afterEachFrame(() => {
    more += 1;
    return true;
  });
  vi.advanceTimersByTime(20);
  const seen = more;
  expect(seen).toBeGreaterThan(0);
  stop();
  vi.advanceTimersByTime(100);
  expect(more).toBe(seen);
});
