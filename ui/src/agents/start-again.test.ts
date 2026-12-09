import { expect, it } from "vitest";
import type { CoordinatorEntry, SessionInfo } from "../lib/protocol";
import { FakeAgentCore } from "./fake-core";
import { canStartAgain, startAgain } from "./start-again";

const info = (over: Partial<SessionInfo> = {}): SessionInfo => {
  const made = new FakeAgentCore().addSession("p1", "Fix the login", { state: "stopped" });
  return { ...made, ...over };
};

it("offers Start again once the work is over or discarded", () => {
  expect(canStartAgain(info(), false)).toBe(true);
  expect(canStartAgain(info({ status: { state: "failed", message: "x" } }), false)).toBe(true);
  expect(canStartAgain(info({ status: { state: "working" } }), false)).toBe(false);
  expect(canStartAgain(info({ status: { state: "working" } }), true)).toBe(true);
});

it("opens the box with the first ask, its chips and how it ran", () => {
  const entries = [
    { id: 4, at_ms: 1, kind: "you", text: "Fix the login form", context: [{ kind: "file", path: "src/login.ts" }] },
    { id: 5, at_ms: 2, kind: "started", reply_to: 4, task: "t1", session: "s1" },
  ] as CoordinatorEntry[];
  const task = info({ model: "opus", effort: "high", account: "work", mode: "isolated" });
  expect(startAgain(task, "coordinator", [], entries)).toEqual({
    text: "Fix the login form",
    how: "coordinator",
    agent: "claude",
    account: "work",
    model: "opus",
    effort: "high",
    context: [{ kind: "file", path: "src/login.ts" }],
  });
  // Not started by the Coordinator: the first message the person wrote, no chips; in the folder.
  const alone = startAgain(
    info({ mode: "direct" }),
    null,
    [
      { kind: "user_text", text: "Note from Ovra", from: "ovra" },
      { kind: "user_text", text: "Rename the loader", from: "person" },
    ],
    [],
  );
  expect([alone.text, alone.how, alone.context]).toEqual(["Rename the loader", "folder", []]);
});
