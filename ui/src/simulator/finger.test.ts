import { afterEach, expect, it, vi } from "vitest";
import type { SimInput } from "../lib/protocol/simulator";
import { Finger } from "./finger";

afterEach(() => {
  vi.useRealTimers();
});

/** A finger whose steps each take `ms` to answer; what it sent, as "phase y". */
function finger(ms = 2, ok = true) {
  const sent: string[] = [];
  const f = new Finger(async (_device: string, input: SimInput) => {
    if (input.kind === "touch") sent.push(`${input.phase} ${input.y}`);
    await new Promise((done) => setTimeout(done, ms));
    return ok;
  });
  return { f, sent };
}

it("moves live, collapsing moves that pile up, and a quick flick lifts without shivering", async () => {
  vi.useFakeTimers();
  const { f, sent } = finger(5);
  f.down("A", { x: 0, y: 9000 });
  for (const y of [8000, 7000, 6000]) f.move({ x: 0, y });
  await vi.advanceTimersByTimeAsync(5);
  // The down answered; only the latest move goes next.
  f.move({ x: 0, y: 5000 });
  const up = f.up({ x: 0, y: 4000 });
  await vi.advanceTimersByTimeAsync(100);
  await up;
  expect(sent).toEqual(["down 9000", "move 6000", "move 4000", "up 4000"]);
});

it("a finger that stood still shivers by a point before it lifts, so the list does not fling", async () => {
  vi.useFakeTimers();
  const { f, sent } = finger();
  f.down("A", { x: 0, y: 9000 });
  f.move({ x: 0, y: 5000 });
  await vi.advanceTimersByTimeAsync(200);
  const up = f.up();
  await vi.advanceTimersByTimeAsync(500);
  await up;
  expect(sent).toEqual([
    "down 9000",
    "move 5000",
    "move 5012",
    "move 5000",
    "move 5012",
    "move 5000",
    "move 5012",
    "move 5000",
    "up 5000",
  ]);
});

it("a wheel scroll is a finger moved the other way, lifted once the wheel pauses", async () => {
  vi.useFakeTimers();
  const { f, sent } = finger();
  f.wheel("A", { x: 5000, y: 5000 }, { x: 0, y: 1000 });
  await vi.advanceTimersByTimeAsync(20);
  f.wheel("A", { x: 5000, y: 5000 }, { x: 0, y: 1000 });
  await vi.advanceTimersByTimeAsync(1000);
  expect(sent[0]).toBe("down 5000");
  expect(sent.slice(1, 3)).toEqual(["move 4000", "move 3000"]);
  expect(sent.at(-1)).toBe("up 3000");
});

it("an AXe without held touches marks the finger broken, so the panel swipes instead", async () => {
  vi.useFakeTimers();
  const { f, sent } = finger(2, false);
  f.down("A", { x: 0, y: 1 });
  f.move({ x: 0, y: 2 });
  await vi.advanceTimersByTimeAsync(10);
  await f.up();
  expect(f.broken).toBe(true);
  expect(sent).toEqual(["down 1"]);
});

it("a wheel past the edge lifts the finger and puts it down again where it began, always lifted at the end", async () => {
  vi.useFakeTimers();
  const { f, sent } = finger();
  for (let i = 0; i < 4; i++) {
    f.wheel("A", { x: 5000, y: 5000 }, { x: 0, y: 2000 });
    await vi.advanceTimersByTimeAsync(20);
  }
  await vi.advanceTimersByTimeAsync(1000);
  const ends = sent.filter((s) => s.startsWith("down") || s.startsWith("up"));
  expect(ends).toEqual(["down 5000", "up 0", "down 5000", "up 3000"]);
});

it("a new down lifts the old finger first", async () => {
  vi.useFakeTimers();
  const { f, sent } = finger();
  f.down("A", { x: 0, y: 1000 });
  f.down("A", { x: 0, y: 2000 });
  const up = f.up();
  await vi.advanceTimersByTimeAsync(50);
  await up;
  expect(sent).toEqual(["down 1000", "up 1000", "down 2000", "up 2000"]);
});
