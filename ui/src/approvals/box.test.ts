import { expect, it } from "vitest";
import type { PermissionRequest } from "../lib/protocol";
import { boxText, resultText } from "./box";
import { claudeCall } from "./claude-calls";

const request = (tool: string, input: unknown, extra: Partial<PermissionRequest> = {}): PermissionRequest => ({
  id: "q1",
  session: "s1",
  project: "p1",
  tool,
  input,
  call: claudeCall(tool, input),
  title: null,
  ...extra,
});

it("shows a command whole, the agent's words as its claim and why it asks", () => {
  const long = `cargo test ${"--flag ".repeat(30)}`.trim();
  const text = boxText(
    request(
      "Bash",
      { command: long, description: "Runs the tests" },
      { reason: { text: "This command requires approval" } },
    ),
  );
  expect(text).toEqual({
    head: "Wants to run a command",
    past: "Wanted to run a command",
    code: long,
    says: "Runs the tests",
    why: "This command requires approval",
  });
  expect(resultText("allow", request("Bash", { command: "ls" }))).toBe(
    "Allowed once. A command that ran cannot be undone.",
  );
});

it("shows an edit as its file and lines, and never puts Ovra's words in the agent's mouth", () => {
  const text = boxText(
    request("Edit", { file_path: "/demo/a.ts", old_string: "a", new_string: "b", replace_all: true }),
  );
  expect(text.head).toBe("Wants to change a file");
  expect(text.code).toBe("/demo/a.ts\n- a\n+ b\nReplaces every match in the file.");
  expect(text.says).toBe("");
  expect(resultText("deny", request("Edit", {}))).toBe("Denied. The agent looks for another way.");
});
