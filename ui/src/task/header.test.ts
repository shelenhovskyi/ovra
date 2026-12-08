import { expect, it } from "vitest";
import { review } from "../inbox/fake-review";
import { waitingFor } from "../kit/status";
import type { AgentStatus } from "../lib/protocol";
import type { PermissionRequest } from "../lib/protocol/permissions";
import { answerSource, type HeaderInput, headerState } from "./header";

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
    input({ status: idle, review: { ...review("r1"), state: "approved", auto_kept: true } }),
    input({ status: { state: "stopped" } }),
    input({ status: { state: "failed", message: "x" }, failed: true, statusSince: NOW - 31 * MIN }),
    input({ statusSince: undefined }),
    input({ status: { state: "preparing" }, failed: true, setupFailed: true, statusSince: NOW - 2 * MIN }),
  ].map((i) => headerState(i).line);
  expect(lines).toEqual([
    "Working · 12 min",
    "Wants approval",
    "Asks you",
    "Ready for review · waiting 1 h",
    "Kept",
    "Kept automatically",
    "Stopped",
    "Failed",
    "Working",
    "Setup failed",
  ]);
});

it("says until when a task waits for its plan's limit to reset", () => {
  const resets = new Date(2026, 11, 2, 18, 40).getTime();
  const now = new Date(2026, 11, 2, 15, 0).getTime();
  expect(headerState(input({ status: { state: "idle" }, planWait: resets, now })).line).toBe(
    "Waits for your plan · until 18:40",
  );
});

it("finds the task an item task came from by the question its title names", () => {
  const asked = { id: "a", title: "What can we take on next", project: "p" };
  const cut = { id: "c", title: "Find the slow tests in the…", project: "p" };
  const item = { id: "i", title: 'Item 3 of the answer to "What can we take on next":', project: "p" };
  const other = { id: "o", title: "What can we take on next", project: "q" };
  expect(answerSource(item, [other, item, asked])).toBe(asked);
  expect(answerSource({ ...item, title: 'Item 1 of the answer to "Find the slow tests in the UI":' }, [cut])).toBe(cut);
  expect(answerSource(asked, [asked, item])).toBeNull();
  expect(answerSource(item, [other])).toBeNull();
});

it("names what a working task waits for once its lead's turn ended, and nothing a watch does", () => {
  const idle: AgentStatus = { state: "idle" };
  const job = (id: string, kind: "command" | "watch") => ({ id, description: `Job ${id}`, kind, started_ms: 0 });
  const lead = { status: idle, title: "Commit and finish", background: [job("w1", "watch")] };
  const part = (title: string, status: AgentStatus) => ({ status, title });
  expect(waitingFor([lead, part("Update Firebase 13", { state: "working" }), part("Done part", idle)])).toBe(
    "Update Firebase 13",
  );
  expect(waitingFor([lead, part("A", { state: "working" }), part("B", { state: "starting" })])).toBe("A and 1 more");
  expect(waitingFor([{ ...lead, background: [job("b1", "command")] }])).toBe('"Job b1"');
  // A watch alone is nothing to wait for; a lead at work says its own word.
  expect(waitingFor([lead])).toBeNull();
  expect(waitingFor([{ ...lead, status: { state: "working" } }, part("A", { state: "working" })])).toBeNull();
  expect(headerState(input({ waitingFor: "Update Firebase 13" })).line).toBe(
    "Working · waiting for Update Firebase 13 · 12 min",
  );
});
