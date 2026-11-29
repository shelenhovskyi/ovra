// The three Safety levels of a project (Settings > Safety, owner's UI/UX
// direction, 2026-11-29). They only choose the policy's existing switches
// (ADR 0015 and its amendment): quiet mode, and whether it still asks before
// commands. Rules, the sandbox and the network allowlist stay as they are.

export type Level = "ask" | "commands" | "own";

export const LEVELS: { id: Level; title: string; line: string }[] = [
  { id: "ask", title: "Ask me first", line: "Asks before edits and commands." },
  { id: "commands", title: "Ask before commands", line: "Edits a separate copy without asking." },
  { id: "own", title: "Work on its own", line: "Inside the sandbox only." },
];

/** The level the policy's switches make; `ask_commands` without quiet changes nothing, so it is "ask". */
export function levelOf(quiet: boolean, askCommands: boolean): Level {
  if (!quiet) return "ask";
  return askCommands ? "commands" : "own";
}

/** The switches a level sets. */
export function switchesFor(level: Level): { quiet: boolean; askCommands: boolean } {
  return { quiet: level !== "ask", askCommands: level === "commands" };
}
