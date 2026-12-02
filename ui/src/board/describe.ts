// Board entries in words for people: who wrote one, who holds what, and who
// changes which file.

import type { Author, BoardEntry } from "../lib/protocol";

export function authorName(author: Author): string {
  switch (author.kind) {
    case "person":
      return "You";
    case "coordinator":
      return "Coordinator";
    case "worker":
      return author.name;
    case "ovra":
      return "Ovra";
  }
}

/**
 * The claims held now as (worker, path) pairs, as the core orders them: by
 * when each was claimed, a path given back and claimed again counting from
 * then. Claims of `inactive` workers (ended, or their work discarded) no
 * longer count, as in the core.
 */
function holders(entries: BoardEntry[], inactive: ReadonlySet<string>): { worker: string; pattern: string }[] {
  let pairs: { worker: string; pattern: string }[] = [];
  for (const { body } of entries) {
    if (body.kind === "claim") {
      for (const pattern of body.paths)
        if (!pairs.some((h) => h.worker === body.worker && h.pattern === pattern))
          pairs.push({ worker: body.worker, pattern });
    } else if (body.kind === "release") {
      pairs = pairs.filter((h) => h.worker !== body.worker || !body.paths.includes(h.pattern));
    }
  }
  return pairs.filter((h) => !inactive.has(h.worker));
}

/** Which paths each worker holds now: its claims less what it gave back, in claim order. */
export function held(entries: BoardEntry[], inactive: ReadonlySet<string> = new Set()): Map<string, string[]> {
  const byWorker = new Map<string, string[]>();
  for (const { worker, pattern } of holders(entries, inactive))
    byWorker.set(worker, [...(byWorker.get(worker) ?? []), pattern]);
  return byWorker;
}

/** The workers whose claims no longer count. */
function inactiveWorkers(changes: WorkerChanges[]): Set<string> {
  return new Set(changes.filter((c) => c.active === false).map((c) => c.worker));
}

/**
 * The files one worker changed, from its review item. `active: false`: it
 * ended or its work was discarded, so its claims no longer count.
 */
export type WorkerChanges = { worker: string; paths: string[]; active?: boolean };

/** One line of "Who changes what": a file, or a claimed path nobody changed yet. */
export type WhoRow = {
  path: string;
  /** Workers whose claims cover it, the one that claimed first (the one the core lets change it) first. */
  claims: string[];
  /** Workers that changed it. */
  changes: string[];
  /** Two or more workers claim or change it. */
  overlap: boolean;
};

/**
 * File to workers, from the claims held now and the files workers changed:
 * the rows where two workers meet first, then by path.
 */
export function whoChanges(entries: BoardEntry[], changes: WorkerChanges[]): WhoRow[] {
  const claimed = holders(entries, inactiveWorkers(changes));
  const rows = new Map<string, WhoRow>();
  const row = (path: string): WhoRow => {
    let found = rows.get(path);
    if (!found) {
      const claims = [...new Set(claimed.filter((h) => covers(h.pattern, path)).map((h) => h.worker))];
      found = { path, claims, changes: [], overlap: false };
      rows.set(path, found);
    }
    return found;
  };
  for (const { worker, paths } of changes)
    for (const path of paths) {
      const r = row(path);
      if (!r.changes.includes(worker)) r.changes.push(worker);
    }
  // A claim that covers no changed file shows as itself.
  for (const { pattern } of claimed) if (![...rows.keys()].some((path) => covers(pattern, path))) row(pattern);
  for (const r of rows.values()) r.overlap = new Set([...r.claims, ...r.changes]).size > 1;
  return [...rows.values()].sort((a, b) => Number(b.overlap) - Number(a.overlap) || a.path.localeCompare(b.path));
}

/**
 * Whether a claimed path covers `path`, as the core matches claims: `*`
 * within a folder, `**` across folders, a trailing `/` for a whole folder.
 */
export function covers(pattern: string, path: string): boolean {
  if (pattern.endsWith("/")) return path === pattern.slice(0, -1) || path.startsWith(pattern);
  let source = "";
  for (const part of pattern.split(/(\*+)/))
    if (part.startsWith("**")) source += ".*";
    else if (part === "*") source += "[^/]*";
    else source += part.replace(/[.+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`^${source}$`, "s").test(path);
}
