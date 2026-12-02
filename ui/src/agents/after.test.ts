import { expect, it } from "vitest";
import { canFollow } from "./after";
import type { SessionRole } from "./sessions.svelte";

const solo = (more: Partial<SessionRole> = {}) =>
  ({
    kind: "worker",
    task: "t1",
    name: "agent",
    coordinator: null,
    attempt: null,
    after: null,
    ...more,
  }) as SessionRole;

it("offers a next task only on one agent's copy whose changes wait and that waits for nothing itself", () => {
  expect(canFollow(solo(), true)).toBe(true);
  expect(canFollow(solo(), false)).toBe(false);
  expect(canFollow(solo({ coordinator: "s1" }), true)).toBe(false);
  expect(canFollow(solo({ attempt: { first: "t1", number: 2 } }), true)).toBe(false);
  expect(canFollow(solo({ after: { first: "s0", start: "on_top", state: "keep_first" } }), true)).toBe(false);
  // Once the task it followed was kept, it can be followed in turn.
  expect(canFollow(solo({ after: { first: "s0", start: "on_top", state: null } }), true)).toBe(true);
  expect(canFollow({ kind: "coordinator", task: "t1" }, true)).toBe(false);
});
