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
    case "clean_up_copies":
      return typeof json?.removed === "number" ? `Removed ${count(json.removed, "copy", "copies")}` : null;
    case "stop_agent":
      return "Agent stopped";
    case "open_in_ui":
      return "Shown in Ovra";
    default:
      return null;
  }
}

/** The tools that start an agent and name its session in their answer's first line (`agent_id`). */
const STARTERS: ReadonlySet<string> = new Set(["spawn_agent", "start_task"].map((t) => PREFIX + t));

/**
 * The session id of the agent a successful answer started: a part (`spawn_agent`) or a task in another project
 * (`start_task`), whose answer's first line names it; null for other answers.
 */
export function spawnedAgent(tool: string | undefined, output: string, failed: boolean): string | null {
  if (failed || tool === undefined || !STARTERS.has(tool)) return null;
  const id = parsed(output.split("\n", 1)[0] ?? "")?.agent_id;
  return typeof id === "string" && id !== "" ? id : null;
}

const SHOTS: ReadonlySet<string> = new Set(
  ["browser_screenshot", "browser_sizes", "browser_diff", "simulator_screenshot", "show_image"].map((t) => PREFIX + t),
);

/** How the core puts a picture a tool answered with in its output (`RESULT_IMAGE` in the core): one line. */
const KEPT_LINE = /^\{"shot":(\d+)\}$/;

/**
 * The ids of the screenshots Ovra kept for the person: from the answer of a
 * screenshot tool or `show_image`, and from any tool's answer that held a
 * picture (a `Read` of a PNG), which the core leaves as a `{"shot":N}` line.
 * Ovra's other tools answer no pictures.
 */
export function shotIds(tool: string, output: string): number[] {
  if (!SHOTS.has(tool) && tool.startsWith(PREFIX)) return [];
  const own = SHOTS.has(tool);
  // Each once: a command can print the same line twice.
  const ids = output.split("\n").flatMap((line) => {
    if (!own) {
      const id = KEPT_LINE.exec(line)?.[1];
      return id !== undefined && Number.isSafeInteger(Number(id)) && Number(id) > 0 ? [Number(id)] : [];
    }
    const id = line.startsWith("{") ? parsed(line)?.shot : undefined;
    return typeof id === "number" && Number.isSafeInteger(id) && id > 0 ? [id] : [];
  });
  return [...new Set(ids)];
}
