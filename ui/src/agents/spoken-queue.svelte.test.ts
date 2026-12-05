import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SPOKEN_GAP_MS, SpokenQueue } from "./spoken-queue.svelte";

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe("SpokenQueue", () => {
  it("reads a line at once, and lines that come within a second together after it", () => {
    const q = new SpokenQueue("Claude: earlier");
    q.say("Claude: earlier");
    expect(q.text).toBe("Claude: earlier");
    q.say("Claude: Plan: one part adds the button.");
    expect(q.text).toBe("Claude: Plan: one part adds the button.");
    q.say("Claude: One question waits for you.");
    q.say("Claude: Decided: the website first.");
    // The first line is not cut short by the next.
    expect(q.text).toBe("Claude: Plan: one part adds the button.");
    vi.advanceTimersByTime(SPOKEN_GAP_MS);
    expect(q.text).toBe("Claude: One question waits for you. Claude: Decided: the website first.");
    q.stop();
  });

  it("reads nothing more once the transcript closed", () => {
    const q = new SpokenQueue();
    q.say("a");
    q.say("b");
    q.stop();
    vi.advanceTimersByTime(SPOKEN_GAP_MS);
    expect(q.text).toBe("a");
  });
});
