// What "New" in Skills and instructions writes: the file of a new skill,
// subagent, command or instructions file from a short template, a hook added
// to `.claude/settings.json`, and a tool server added to `.mcp.json`. Only
// the person writes these, on their press: agents cannot change them (the
// sandbox keeps them read-only).

import type { CatalogKind } from "../lib/protocol";
import type { Scope } from "./files";

/** The "New" menu, in the order the list shows the kinds. */
export const NEW_KINDS: { kind: CatalogKind; label: string }[] = [
  { kind: "rules", label: "Instructions file" },
  { kind: "skill", label: "Skill" },
  { kind: "subagent", label: "Subagent" },
  { kind: "command", label: "Command" },
  { kind: "hook", label: "Hook" },
  { kind: "mcp_server", label: "Tool server" },
];

/** The kinds "New" makes at `scope`: an account has no tool servers of its own folder. */
export function newKinds(scope: Scope): { kind: CatalogKind; label: string }[] {
  return scope === "project" ? NEW_KINDS : NEW_KINDS.filter((k) => k.kind !== "mcp_server");
}

/** Where hooks are written: the project's shared settings, or the account's. */
export function settingsFile(scope: Scope): string {
  return scope === "project" ? ".claude/settings.json" : "settings.json";
}
export const SERVERS_FILE = ".mcp.json";

/** Why `name` cannot name a skill, subagent or command; null when it can. */
export function nameProblem(name: string): string | null {
  if (name === "") return "Give it a name.";
  if (name.length > 64) return "Use at most 64 characters.";
  if (!/^[a-z0-9][a-z0-9-]*$/.test(name)) return "Use lowercase letters, digits and hyphens.";
  return null;
}

/** A folder of the project as typed ("ui/", "./ui"), or null when it is not one. */
export function folderPath(folder: string): string | null {
  const parts = folder
    .trim()
    .replace(/\\/g, "/")
    .split("/")
    .filter((part) => part !== "" && part !== ".");
  if (folder.trim().startsWith("/") || parts.some((part) => part === "..")) return null;
  return parts.join("/");
}

export type Made = { path: string; text: string };

/**
 * The new file of a skill, subagent, command or instructions file; at the
 * account (`personal`) paths are inside its folder and the instructions
 * file is its `CLAUDE.md`.
 */
export function newFile(
  kind: "rules" | "skill" | "subagent" | "command",
  name: string,
  description: string,
  scope: Scope = "project",
): Made {
  const about = description.trim().replace(/\s+/g, " ");
  const base = scope === "project" ? ".claude/" : "";
  switch (kind) {
    case "rules": {
      if (scope === "personal") return { path: "CLAUDE.md", text: `${about || "How I like to work."}\n` };
      const path = name === "" ? "AGENTS.md" : `${name}/AGENTS.md`;
      const title = name === "" ? "AGENTS.md" : `${name}/`;
      return { path, text: `# ${title}\n\n${about || "Instructions for agents that work here."}\n` };
    }
    case "skill":
      return {
        path: `${base}skills/${name}/SKILL.md`,
        text: `---\nname: ${name}\ndescription: ${about}\n---\n\n# ${name}\n\nSteps to follow:\n\n1. \n`,
      };
    case "subagent":
      return {
        path: `${base}agents/${name}.md`,
        text: `---\nname: ${name}\ndescription: ${about}\n---\n\nYou are a helper that ${about ? lowerFirst(about) : "…"}\n`,
      };
    case "command":
      return {
        path: `${base}commands/${name}.md`,
        text: `---\ndescription: ${about}\n---\n\n${about || "What to do."}\n\n$ARGUMENTS\n`,
      };
  }
}

function lowerFirst(text: string): string {
  return text.charAt(0).toLowerCase() + text.slice(1);
}

/** The moments a hook made here can run at, in words. */
export const HOOK_MOMENTS = [
  {
    id: "edit",
    label: "After the agent edits a file",
    event: "PostToolUse",
    matcher: "Edit|MultiEdit|Write",
    when: "every time the agent edits a file",
  },
  {
    id: "command",
    label: "Before the agent runs a command",
    event: "PreToolUse",
    matcher: "Bash",
    when: "before every command the agent runs, and it can stop the command",
  },
  { id: "stop", label: "When the agent finishes", event: "Stop", matcher: null, when: "every time the agent finishes" },
  {
    id: "start",
    label: "When a session starts",
    event: "SessionStart",
    matcher: null,
    when: "at the start of every session, and the agent reads what it prints",
  },
  {
    id: "prompt",
    label: "When you send a message",
    event: "UserPromptSubmit",
    matcher: null,
    when: "every time you send a message, and the agent reads what it prints",
  },
] as const;

export type HookMoment = (typeof HOOK_MOMENTS)[number];

/** The one sentence a person reads before a hook is saved. */
export function hookRisk(moment: HookMoment, scope: Scope = "project"): string {
  const where = scope === "project" ? "" : " in every project";
  return `Claude will run this command on its own, without asking, ${moment.when}${where}. That holds when you use Claude outside Ovra too.`;
}

/** Parses a JSON settings file into an object, or says why it cannot be added to. */
function settingsObject(text: string | null, path: string): Record<string, unknown> {
  if (text === null || text.trim() === "") return {};
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    throw new Error(`${path} is not valid JSON. Fix it first.`);
  }
  if (typeof parsed !== "object" || parsed === null || Array.isArray(parsed)) {
    throw new Error(`${path} is not a JSON object. Fix it first.`);
  }
  return parsed as Record<string, unknown>;
}

function child(object: Record<string, unknown>, key: string, path: string): Record<string, unknown> {
  const value = object[key] ?? {};
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new Error(`"${key}" in ${path} is not an object. Fix it first.`);
  }
  object[key] = value;
  return value as Record<string, unknown>;
}

function json(object: Record<string, unknown>): string {
  return `${JSON.stringify(object, null, 2)}\n`;
}

/** A settings file (`path`) with one more command hook at `moment`. */
export function withHook(
  text: string | null,
  moment: HookMoment,
  command: string,
  path = settingsFile("project"),
): string {
  const settings = settingsObject(text, path);
  const hooks = child(settings, "hooks", path);
  const list = hooks[moment.event] ?? [];
  if (!Array.isArray(list)) throw new Error(`"hooks.${moment.event}" in ${path} is not a list. Fix it first.`);
  const entry = { type: "command", command: command.trim() };
  list.push(moment.matcher ? { matcher: moment.matcher, hooks: [entry] } : { hooks: [entry] });
  hooks[moment.event] = list;
  return json(settings);
}

/** Why `name` cannot name a tool server; null when it can (the core turns on only such names). */
export function serverNameProblem(name: string): string | null {
  if (name === "") return "Give it a name.";
  if (name.length > 64) return "Use at most 64 characters.";
  if (!/^[A-Za-z0-9_-]+$/.test(name)) return "Use letters, digits, hyphens and underscores.";
  if (name.includes("__")) return "Do not use two underscores in a row.";
  if (name.toLowerCase().startsWith("ovra")) return "Names starting with “ovra” are Ovra's own.";
  return null;
}

/**
 * `.mcp.json` with one more server: an `https://` address is a remote
 * server, anything else the command that starts a local one.
 */
export function withServer(text: string | null, name: string, target: string): string {
  const file = settingsObject(text, SERVERS_FILE);
  const servers = child(file, "mcpServers", SERVERS_FILE);
  if (Object.hasOwn(servers, name)) throw new Error(`A server named “${name}” is already there.`);
  const trimmed = target.trim();
  if (/["'\\]/.test(trimmed)) throw new Error(`For quoted arguments, add it, then edit ${SERVERS_FILE}.`);
  if (/^http:\/\//i.test(trimmed)) throw new Error("Use an https:// address.");
  if (/^https:\/\//i.test(trimmed)) {
    servers[name] = { type: "http", url: trimmed };
  } else {
    const [command, ...args] = trimmed.split(/\s+/);
    if (!command) throw new Error("Give the command that starts it, or its https:// address.");
    servers[name] = args.length > 0 ? { command, args } : { command };
  }
  return json(file);
}
