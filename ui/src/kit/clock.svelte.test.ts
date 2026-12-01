import { expect, it, vi } from "vitest";
import { clock, tickClock } from "./clock.svelte";

it("moves one clock while anything shows a time, and stops with the last", () => {
  vi.useFakeTimers({ now: 0 });
  const card = tickClock();
  const header = tickClock();
  vi.advanceTimersByTime(30_000);
  expect(clock.now).toBe(30_000);
  card();
  vi.advanceTimersByTime(30_000);
  expect(clock.now).toBe(60_000);
  header();
  vi.advanceTimersByTime(30_000);
  expect(clock.now).toBe(60_000);
  vi.useRealTimers();
});
