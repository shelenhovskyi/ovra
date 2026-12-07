// What Ovra's own tools (`mcp__ovra__*`) answered, in words. Their output is
// JSON or a short line for the agent, with session ids the person never sees;
// the transcript shows this line and folds the raw answer away.

const PREFIX = "mcp__ovra__";

function parsed(output: string): Record<string, unknown> | null {
  try {
    const value: unknown = JSON.parse(output);
    return typeof value === "object" && value !== null && !Array.isArray(value)
      ? (value as Record<string, unknown>)
      : null;
  } catch {
    return null;
  }
}

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

/**
 * A plain line for a successful answer of Ovra's tool `tool`; null for other tools or answers it does not know.
 * `part` names a part for the person by its session id (its title), where one is known.
 */
export function ideResult(tool: string, output: string, part?: (id: string) => string | undefined): string | null {
  if (!tool.startsWith(PREFIX)) return null;
  const json = parsed(output);
  switch (tool.slice(PREFIX.length)) {
    case "spawn_agent": {
      const titled = typeof json?.agent_id === "string" ? part?.(json.agent_id) : undefined;
      const name = titled ?? (typeof json?.name === "string" ? json.name : null);
      const branch = typeof json?.branch === "string" ? json.branch : null;
      if (!name) return null;
      return `Agent ${name} started on a separate copy of the project${branch ? ` (branch ${branch})` : ""}`;
    }
    case "list_agents":
      return Array.isArray(json?.agents) ? `Listed ${count(json.agents.length, "agent", "agents")}` : null;
    case "read_output":
      return Array.isArray(json?.messages) ? `Read ${count(json.messages.length, "message", "messages")}` : null;
    case "request_review":
      return Array.isArray(json?.files)
        ? `Ready for review, ${count(json.files.length, "changed file", "changed files")}`
        : null;
    case "send_message":
    case "message_task":
      return "Message sent";
    case "list_tasks":
      return Array.isArray(json?.tasks) ? `Listed ${count(json.tasks.length, "task", "tasks")}` : null;
    case "stop_agent":
      return "Agent stopped";
    case "open_in_ui":
      return "Shown in Ovra";
    default:
      return null;
  }
}

const SHOTS: ReadonlySet<string> = new Set(
  ["browser_screenshot", "browser_sizes", "browser_diff", "simulator_screenshot", "show_image"].map((t) => PREFIX + t),
);

/** The ids of the screenshots Ovra kept for the person, from the answer of a screenshot tool or `show_image`. */
export function shotIds(tool: string, output: string): number[] {
  if (!SHOTS.has(tool)) return [];
  return output.split("\n").flatMap((line) => {
    const id = line.startsWith("{") ? parsed(line)?.shot : undefined;
    return typeof id === "number" && Number.isSafeInteger(id) && id > 0 ? [id] : [];
  });
}
