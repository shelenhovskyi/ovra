// Folders outside the project that agents may read, or write
// (docs/specs/unsandboxed-rules.md, "Folders outside the project"). Each is
// kept as rules of two pseudo-tools whose match is the folder's full path;
// the three levels Settings > Safety shows are made of them.

import type { PolicyRule } from "../lib/protocol";

export const READ_FOLDER = "ReadFolder";
const WRITE_FOLDER = "WriteFolder";
export const FOLDER_TOOLS = [READ_FOLDER, WRITE_FOLDER];

export type FolderLevel = "read" | "ask_write" | "write";

export const FOLDER_LEVELS: { id: FolderLevel; title: string }[] = [
  { id: "read", title: "Read only" },
  { id: "ask_write", title: "Read, ask before writing" },
  { id: "write", title: "Read and write" },
];

/** The rules a level is made of. */
function rulesFor(folder: string, level: FolderLevel): PolicyRule[] {
  const read: PolicyRule = { tool: READ_FOLDER, match: folder, action: "auto" };
  if (level === "ask_write") return [read];
  return [read, { tool: WRITE_FOLDER, match: folder, action: level === "read" ? "deny" : "auto" }];
}

/**
 * The folders the rules name, each at the level its rules make. A folder
 * whose rules make no level (a `WriteFolder` rule alone) shows the nearest
 * one that does not allow more: a `deny` reads as "Read only".
 */
export function foldersOf(rules: PolicyRule[]): { folder: string; level: FolderLevel }[] {
  const folders = new Map<string, { read: boolean; write?: "auto" | "deny" }>();
  for (const rule of rules) {
    if (!FOLDER_TOOLS.includes(rule.tool) || rule.match === undefined) continue;
    const seen = folders.get(rule.match) ?? { read: false };
    if (rule.tool === READ_FOLDER) seen.read ||= rule.action === "auto";
    else if (rule.action === "deny" || (rule.action === "auto" && seen.write !== "deny")) seen.write = rule.action;
    folders.set(rule.match, seen);
  }
  return [...folders].map(([folder, { write }]) => ({
    folder,
    level: write === "deny" ? "read" : write === "auto" ? "write" : "ask_write",
  }));
}

/** `rules` with `folder` at `level` in place of its old rules, or without it for null. */
export function withFolder(rules: PolicyRule[], folder: string, level: FolderLevel | null): PolicyRule[] {
  const index = rules.findIndex((r) => FOLDER_TOOLS.includes(r.tool) && r.match === folder);
  const rest = rules.filter((r) => !(FOLDER_TOOLS.includes(r.tool) && r.match === folder));
  if (level === null) return rest;
  const at = index < 0 ? rest.length : index;
  return [...rest.slice(0, at), ...rulesFor(folder, level), ...rest.slice(at)];
}

/**
 * Why the core would refuse `folder` (`policy/folders.rs`, `refused`), in
 * plain words, or null.
 */
export function folderProblem(folder: string): string | null {
  const windows = /^[A-Za-z]:[\\/]/.test(folder);
  if (!folder.startsWith("/") && !windows) return "Write the folder's full path, such as /Users/you/Projects/docs.";
  if (/[/\\]$/.test(folder)) return "Leave out the slash at the end.";
  const names = folder
    .slice(windows ? 3 : 1)
    .split(/[/\\]/)
    .filter((name) => name !== "");
  if (names.some((name) => name === "." || name === "..")) return "Write the path without . or .. parts.";
  if (names.some((name) => name.startsWith(".") || /[*?[~$%]/.test(name)))
    return "Name a plain folder: not a hidden one such as .ssh, and no patterns.";
  const plain = names.map((name) => name.replace(/[. ]+$/, "").toLowerCase());
  const [first, second] = plain;
  if (
    plain.some((name) => SETTINGS_FOLDERS.includes(name)) ||
    (first !== undefined && SYSTEM_FOLDERS.includes(first)) ||
    (first === "var" && second !== "home")
  )
    return "Name a folder of your own, not the system's or apps' settings.";
  if (names.length <= (first === "var" ? 3 : 2))
    return "Name a folder below your home folder, not the home folder or one above it.";
  return null;
}

/** The core's `SYSTEM_FOLDERS` (`policy/folders.rs`): never a person's own. */
const SYSTEM_FOLDERS = [
  "run",
  "proc",
  "sys",
  "dev",
  "tmp",
  "etc",
  "usr",
  "bin",
  "sbin",
  "lib",
  "lib32",
  "lib64",
  "libx32",
  "boot",
  "root",
  "private",
  "system",
  "library",
  "applications",
  "cores",
  "snap",
  "nix",
  "windows",
  "programdata",
  "program files",
  "program files (x86)",
];

/** Apps' settings and logins in a home folder, at any depth. */
const SETTINGS_FOLDERS = ["library", "appdata"];

/** A folder's last name, for labels; the full path goes in its title. */
export function folderName(folder: string): string {
  return (
    folder
      .split(/[/\\]/)
      .filter((name) => name !== "")
      .pop() ?? folder
  );
}
