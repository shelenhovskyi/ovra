import { expect, it } from "vitest";
import type { PermissionRequest } from "../lib/protocol";
import { allowLabel, boxText, identical, resultText } from "./box";
import { claudeCall } from "./claude-calls";
import { KEY_TOOL } from "./describe";

const tool = (name: string, input: unknown, extra: Partial<PermissionRequest> = {}) => ({
  kind: "tool" as const,
  request: {
    id: "q1",
    session: "s1",
    project: "p1",
    tool: name,
    input,
    call: claudeCall(name, input),
    title: null,
    ...extra,
  },
});

it("shows a command whole, the agent's words as its claim and why it asks", () => {
  const long = `cargo test ${"--flag ".repeat(30)}`.trim();
  const asked = tool(
    "Bash",
    { command: long, description: "Runs the tests" },
    { reason: { text: "This command requires approval" } },
  );
  expect(boxText(asked)).toEqual({
    head: "Wants to run a command",
    past: "Wanted to run a command",
    code: long,
    says: "Runs the tests",
    why: "This command requires approval",
  });
  expect([allowLabel(asked), resultText("allow", asked)]).toEqual([
    "Allow once",
    "Allowed once. A command that ran cannot be undone.",
  ]);
});

it("shows an edit as its file and lines, and never puts Ovra's words in the agent's mouth", () => {
  const asked = tool("Edit", { file_path: "/demo/a.ts", old_string: "a", new_string: "b", replace_all: true });
  const text = boxText(asked);
  expect(text.head).toBe("Wants to change a file");
  expect(text.code).toBe("/demo/a.ts\n- a\n+ b\nReplaces every match in the file.");
  expect(text.says).toBe("");
  expect(resultText("deny", asked)).toBe("Denied. The agent looks for another way.");
});

it("says that a key, once allowed, holds for the task, and names the site a browser may open", () => {
  const key = tool(KEY_TOOL, { key: "GITHUB_TOKEN", host: "api.github.com" });
  expect([boxText(key).head, allowLabel(key), resultText("allow", key)]).toEqual([
    "Wants to use one of your keys",
    "Allow for this task",
    "Allowed for this task.",
  ]);
  const site = { kind: "site" as const, ask: { page: "p", session: "s1", origin: "https://docs.rs" } };
  expect([boxText(site).code, allowLabel(site), resultText("allow", site)]).toEqual([
    "https://docs.rs",
    "Allow",
    "Allowed: the agent may open https://docs.rs.",
  ]);
});

it("counts the requests that would do exactly the same", () => {
  const { request } = tool("Bash", { command: "ls" });
  const other = { ...request, id: "q2", input: { command: "pwd" } };
  expect(identical([request, { ...request, id: "q3" }, other], request)).toBe(2);
});
