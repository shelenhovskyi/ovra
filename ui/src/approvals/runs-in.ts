// Where a request runs, as an approval box says it: "its copy of spark-api",
// "your folder spark-api". A command that first moves to another folder
// (`cd /elsewhere && …`, `git -C /elsewhere …`) runs there, not in the copy:
// the box names that folder, so an Allow is never given for the wrong place.
// Words only: the core's policy decides what asks.

import type { PermissionRequest, Project, SessionMode } from "../lib/protocol";

/** Splits a command line into its simple commands' words; quotes kept out, no expansion. */
function commands(line: string): string[][] {
  const out: string[][] = [];
  let words: string[] = [];
  let word = "";
  let quote: string | null = null;
  let started = false;
  const end = () => {
    if (started) words.push(word);
    word = "";
    started = false;
  };
  for (let i = 0; i < line.length; i++) {
    const c = line[i] as string;
    if (quote) {
      if (c === quote) quote = null;
      else if (c === "\\" && quote === '"' && i + 1 < line.length) word += line[++i];
      else word += c;
      continue;
    }
    if (c === "'" || c === '"') {
      quote = c;
      started = true;
    } else if (c === "\\" && i + 1 < line.length) {
      word += line[++i];
      started = true;
    } else if (c === " " || c === "\t") end();
    else if (c === "\n" || c === ";" || c === "&" || c === "|" || c === "(" || c === ")") {
      end();
      if (words.length > 0) out.push(words);
      words = [];
    } else {
      word += c;
      started = true;
    }
  }
  end();
  if (words.length > 0) out.push(words);
  return out;
}

/** `path` made absolute against `from`, with `.` and `..` worked out; null for what cannot be known here (`~`, `$HOME`). */
function resolve(from: string, path: string): string | null {
  if (path.startsWith("~") || path.includes("$")) return null;
  const parts = (path.startsWith("/") ? path : `${from}/${path}`).split("/");
  const out: string[] = [];
  for (const part of parts) {
    if (part === "" || part === ".") continue;
    if (part === "..") out.pop();
    else out.push(part);
  }
  return `/${out.join("/")}`;
}

function inside(folder: string, path: string): boolean {
  const root = folder.replace(/\/+$/, "");
  return path === root || path.startsWith(`${root}/`);
}

/**
 * The folder outside `cwd` a shell command moves to or points git at, as
 * written; null when it stays in `cwd`. A target that cannot be worked out
 * here (`cd ~/x`, `cd $DIR`, a bare `cd` that goes home) counts as outside.
 */
export function leaves(command: string, cwd: string): string | null {
  for (const words of commands(command)) {
    const at = words.findIndex((w) => !/^[A-Za-z_][A-Za-z0-9_]*=/.test(w));
    const name = words[at];
    if (name === undefined) continue;
    const args = words.slice(at + 1);
    let target: string | undefined;
    if (name === "cd" || name === "pushd" || name === "chdir") {
      const arg = args.find((a) => a !== "-P" && a !== "-L" && a !== "--");
      target = arg ?? "~";
    } else if (name === "git") {
      const flag = args.indexOf("-C");
      if (flag >= 0) target = args[flag + 1];
    }
    if (target === undefined) continue;
    if (target === "-") return "the folder it was in before";
    const path = resolve(cwd, target);
    if (path === null) return target;
    if (!inside(cwd, path)) return path;
  }
  return null;
}

/** The session's folder in words: "its copy of spark-api"; "" for a session not known yet: no guess. */
function folder(mode: SessionMode | undefined, project: Project | null, request: PermissionRequest): string {
  const name = project && project.id === request.project ? project.name : "another project";
  if (mode === "direct") return `your folder ${name}`;
  if (mode === "research") return `your folder ${name}, reading only`;
  return mode === "isolated" ? `its copy of ${name}` : "";
}

/** What the approval box says after "in": where `request` runs. `project` is the window's. */
export function runsIn(request: PermissionRequest, mode: SessionMode | undefined, project: Project | null): string {
  const home = folder(mode, project, request);
  const input = request.input as { command?: unknown } | null;
  const command = request.tool === "Bash" && typeof input?.command === "string" ? input.command : null;
  const away = command !== null && request.cwd ? leaves(command, request.cwd) : null;
  if (away === null) return home;
  return home ? `${away}, outside ${home}` : `${away}, outside its folder`;
}

/** `runsIn` only where it is not the usual place: a command that leaves its folder, or another project's request. */
export function runsAway(request: PermissionRequest, mode: SessionMode | undefined, project: Project | null): string {
  const input = request.input as { command?: unknown } | null;
  const command = request.tool === "Bash" && typeof input?.command === "string" ? input.command : null;
  const away = command !== null && request.cwd ? leaves(command, request.cwd) !== null : false;
  return away || (project !== null && project.id !== request.project) ? runsIn(request, mode, project) : "";
}
