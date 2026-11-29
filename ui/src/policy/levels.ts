// The three Safety levels of a project (Settings > Safety, owner's UI/UX
// direction, 2026-11-29). They only choose the policy's existing switches
// (ADR 0015 and its amendment): quiet mode, and whether it still asks before
// commands. Rules, the sandbox and the network allowlist stay as they are.

import type { SandboxCheck } from "../lib/protocol";

export type Level = "ask" | "commands" | "own";

export const LEVELS: { id: Level; title: string; line: string }[] = [
  { id: "ask", title: "Ask me first", line: "Asks before edits and commands." },
  { id: "commands", title: "Ask before commands", line: "In a separate copy, edits do not ask." },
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

/**
 * Why the levels above "ask" change nothing on this computer, from the
 * setup check; null when they work. Quiet mode applies only under a sandbox
 * the core trusts (`SandboxCheck.quiet`).
 */
export function quietBlocked(sandbox: SandboxCheck): string | null {
  if (sandbox.state === "available") {
    return sandbox.quiet ? null : "These need a sandbox this computer does not have yet.";
  }
  if (/macOS sandbox has not been tested/i.test(sandbox.reason)) {
    return "These need the sandbox. The Mac sandbox is not on yet.";
  }
  return "These need the sandbox, which this computer does not have.";
}
