import { expect, it } from "vitest";
import type { Needs, Word } from "../kit/status";
import type { Need } from "../needs/queue";
import { partLine, railMark, railMarkText } from "./model";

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

const MIN = 60_000;
const at = 100 * MIN;
const line = (over: Partial<Parameters<typeof partLine>[0]>) =>
  partLine({ word: "working", need: null, step: null, stuck: null, since: null, now: at, ...over });

it("says under an agent's name what it does now and for how long, or why it may be stuck", () => {
  expect(line({ step: "Running npm test", since: at - 2 * MIN })).toEqual({
    text: "Running npm test · 2 min",
    warm: false,
  });
  // Under a minute the step alone; the time comes once it counts.
  expect(line({ step: "Reading model.ts", since: at - 20_000 })).toEqual({ text: "Reading model.ts", warm: false });
  expect(line({ step: "Running npm test", stuck: "No progress for 6 min", since: at })).toEqual({
    text: "No progress for 6 min",
    warm: true,
  });
  // Work left in the background: how long, the word already says what.
  expect(line({ word: "background", since: at - 3 * MIN })).toEqual({ text: "3 min", warm: false });
  expect(line({})).toBeNull();
});

it("says since when a finished or stopped agent is so, and nothing for one that waits its turn", () => {
  expect(line({ word: "stopped", since: at - 12 * MIN })).toEqual({ text: "12 min ago", warm: false });
  expect(line({ word: "kept", since: at - 10_000 })).toEqual({ text: "Just now", warm: false });
  expect(line({ word: "stopped" })).toBeNull();
  expect(line({ word: "queued", since: at - 5 * MIN })).toBeNull();
});

it("says what waits of an agent: its question, warm; a failure as the Needs you list says it", () => {
  const base = { key: "k", lead: "t1", session: "t1", task: "k1", since: null };
  const question = {
    ...base,
    kind: "question",
    what: "question",
    asker: "w1",
    entry: { body: { kind: "question", text: "Which Stripe API version should it use?" } },
  } as unknown as Need;
  expect(line({ word: "asks-you", need: question })).toEqual({
    text: "Which Stripe API version should it use?",
    warm: true,
  });
  const failed = { ...base, kind: "failed", what: "failed", message: "The agent exited." } as Need;
  expect(line({ word: "failed", need: failed })?.warm).toBe(false);
});

it("leaves out of the line what the word beside it already says", () => {
  const base = { key: "k", lead: "t1", session: "w1", task: "k1", since: null };
  const plan = { ...base, kind: "approval", what: "plan" } as Need;
  expect(line({ word: "wants-approval", need: plan })).toBeNull();
  const check = {
    ...base,
    kind: "failed",
    what: "check",
    review: { check: { command: "npm test" } },
  } as unknown as Need;
  expect(line({ word: "check-failed", need: check })).toEqual({ text: "npm test", warm: false });
});
