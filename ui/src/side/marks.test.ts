import { expect, it } from "vitest";
import { change, review } from "../inbox/fake-review";
import type { AgentMessage } from "../lib/protocol";
import { changesKey, commandRuns, railMarks, tabMarkText } from "./marks";

const bash = (id: string): AgentMessage => ({ kind: "tool_use", id, name: "Bash", input: { command: "npm test" } });
const result = (id: string): AgentMessage => ({ kind: "tool_result", tool_use_id: id, output: "ok", is_error: false });

it("tells a running command by a Bash call without a result, only while the turn runs", () => {
  expect(commandRuns([bash("a"), result("a"), bash("b")], true)).toBe(true);
  expect(commandRuns([bash("a"), result("a")], true)).toBe(false);
  expect(commandRuns([{ kind: "tool_use", id: "r", name: "Read", input: {} }], true)).toBe(false);
  // A turn stopped mid-command never gets its result.
  expect(commandRuns([bash("b")], false)).toBe(false);
});

it("keys a task's changes by file and line counts, its parts' too, in any order", () => {
  const part = review("r2", { session: "s2", files: [change("b.ts")] });
  const items = [review("r1", { files: [change("a.ts", { additions: 2 })] }), part];
  const key = changesKey(["s1", "s2"], items);
  expect(key).toBe(changesKey(["s2", "s1"], items));
  expect(key).not.toBe(changesKey(["s1"], items));
  const more = [review("r1", { files: [change("a.ts", { additions: 3 })] }), part];
  expect(changesKey(["s1", "s2"], more)).not.toBe(key);
  expect(changesKey(["s9"], items)).toBe("");
});

it("marks only what is live, new or waits, and reads each out", () => {
  const none = { newChanges: false, commands: false, preview: false, terminal: false, simulator: false, git: null };
  expect(railMarks(none)).toEqual({});
  expect(
    railMarks({ newChanges: true, commands: true, preview: true, terminal: true, simulator: true, git: "rebase" }),
  ).toEqual({
    changes: "new",
    commands: "live",
    preview: "live",
    terminal: "live",
    simulator: "live",
    git: "waits",
  });
  expect([
    tabMarkText("changes", "new"),
    tabMarkText("preview", "live"),
    tabMarkText("simulator", "live"),
    tabMarkText("terminal", "live"),
    tabMarkText("git", "waits", "cherry_pick"),
  ]).toEqual([
    "new changes",
    "a server runs",
    "a simulator runs",
    "a command runs",
    "a cherry-pick waits to be finished",
  ]);
});

it("reads only the turn that runs: a command of an earlier turn ran its course", () => {
  const user: AgentMessage = { kind: "user_text", text: "again", from: "person" };
  expect(commandRuns([bash("a"), user], true)).toBe(false);
  expect(commandRuns([user, bash("b")], true)).toBe(true);
});
