import { expect, it } from "vitest";
import type { Needs, Word } from "../kit/status";
import { railMark, railMarkText } from "./model";

it("marks the rail's Agents button by what waits for the person, and not at all once all are finished", () => {
  const a = (word: Word, needs: Needs | null = null) => ({ word, needs });
  expect(railMark([a("working"), a("asks-you", "question"), a("failed", "failed")])).toEqual({ kind: "waits" });
  expect(railMark([a("working"), a("setup-failed", "failed")])).toEqual({ kind: "failed" });
  // A part that failed with nothing in Needs you is its coordinator's to handle; a result held back is not yet the person's.
  expect(railMark([a("working"), a("background"), a("failed"), a("ready-for-review")])).toEqual({
    kind: "working",
    count: 2,
  });
  expect(railMark([a("kept"), a("stopped"), a("no-changes")])).toBeNull();
  expect(
    [
      { kind: "waits" } as const,
      { kind: "failed" } as const,
      ...[1, 2].map((count) => ({ kind: "working" as const, count })),
    ].map(railMarkText),
  ).toEqual(["an agent waits for you", "an agent failed", "1 agent working", "2 agents working"]);
});
