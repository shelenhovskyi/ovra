// The side's Terminal tab for a task without a terminal of its own: the
// commands its agents ran, from their conversations, each with what it
// printed. Read only: the person's own shells are on the project's side.

import type { AgentMessage } from "../lib/protocol";

export type AgentCommand = {
  /** The tool call's id, unique in the conversation. */
  id: string;
  command: string;
  /** What it printed; null while it runs. */
  output: string | null;
  failed: boolean;
};

/** The Bash calls in `messages`, in the order they ran, each with its result once it came. */
export function agentCommands(messages: readonly AgentMessage[]): AgentCommand[] {
  const results = new Map<string, { output: string; failed: boolean }>();
  for (const m of messages)
    if (m.kind === "tool_result") results.set(m.tool_use_id, { output: m.output, failed: m.is_error });
  const out: AgentCommand[] = [];
  for (const m of messages) {
    if (m.kind !== "tool_use" || m.name !== "Bash") continue;
    const input = m.input as { command?: unknown } | null;
    if (typeof input?.command !== "string") continue;
    const result = results.get(m.id);
    out.push({ id: m.id, command: input.command, output: result?.output ?? null, failed: result?.failed ?? false });
  }
  return out;
}

/** The last line of what a command printed, for its folded row: where an error or a test summary says how it ended. */
export function lastLine(output: string | null): string {
  if (output === null) return "Running…";
  const lines = output.split("\n");
  for (let i = lines.length - 1; i >= 0; i--) {
    const line = lines[i] ?? "";
    if (line.trim() !== "") return line;
  }
  return "Printed nothing.";
}
