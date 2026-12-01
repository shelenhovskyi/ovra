import { expect, it } from "vitest";
import { review } from "../inbox/fake-review";
import type { PermissionRequest } from "../lib/protocol/permissions";
import { type HeaderInput, headerState, reposTag } from "./header";

const MIN = 60_000;
const NOW = 100 * MIN;

function input(change: Partial<HeaderInput> = {}): HeaderInput {
  return {
    status: { state: "working" },
    statusSince: NOW - 12 * MIN,
    review: null,
    approval: null,
    question: null,
    failed: false,
    now: NOW,
    ...change,
  };
}

it("says the task's word with how long it waits for the person or has worked", () => {
  const request: PermissionRequest = {
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: {},
    title: null,
    asked_ms: NOW - 9 * MIN,
  };
  const question = {
    id: "b1",
    author: { kind: "coordinator" as const },
    body: { kind: "question" as const, to: { kind: "person" as const }, text: "Which?" },
    at_ms: NOW - 24 * MIN,
  };
  const idle = { state: "idle" } as const;
  const lines = [
    input(),
    input({ approval: request }),
    input({ question, status: idle }),
    input({ status: idle, review: { ...review("r1"), state: "open", ready_ms: NOW - 60 * MIN } }),
    input({ status: idle, review: { ...review("r1"), state: "approved" } }),
    input({ status: { state: "stopped" } }),
    input({ status: { state: "failed", message: "x" }, failed: true, statusSince: NOW - 31 * MIN }),
    input({ statusSince: undefined }),
  ].map((i) => headerState(i).line);
  expect(lines).toEqual([
    "Working · 12 min",
    "Wants approval · waiting 9 min",
    "Asks you · waiting 24 min",
    "Ready for review · waiting 1 h",
    "Kept",
    "Stopped",
    "Stopped · waiting 31 min",
    "Working",
  ]);
});

it("tags only a task that changes more than its project's repository", () => {
  expect([reposTag(["api"]), reposTag(["api", "web", "docs"])]).toEqual([null, "3 repositories"]);
});
