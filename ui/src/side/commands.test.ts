import { expect, it } from "vitest";
import type { AgentMessage } from "../lib/protocol";
import { agentCommands, firstLine } from "./commands";

it("lists the agent's shell commands in order, each with what it printed once it came", () => {
  const messages: AgentMessage[] = [
    { kind: "tool_use", id: "a", name: "Bash", input: { command: "cargo test" } },
    { kind: "tool_use", id: "b", name: "Read", input: { file_path: "a.rs" } },
    { kind: "tool_result", tool_use_id: "a", output: "\ntest result: ok\n", is_error: false },
    { kind: "tool_use", id: "c", name: "Bash", input: { command: "false" } },
    { kind: "tool_result", tool_use_id: "c", output: "", is_error: true },
    { kind: "tool_use", id: "d", name: "Bash", input: { command: "sleep 9" } },
  ];
  const commands = agentCommands(messages);
  expect(commands.map((c) => [c.command, firstLine(c.output), c.failed])).toEqual([
    ["cargo test", "test result: ok", false],
    ["false", "Printed nothing.", true],
    ["sleep 9", "Running…", false],
  ]);
});
