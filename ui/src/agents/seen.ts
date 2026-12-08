// What the agent looked at in a burst of steps (owner, 2026-12-08: "the
// pictures get lost among the commands"): the pictures Ovra kept for the
// person (`shotIds`), and the videos it read or ran a command on, in order,
// for the thumbnails on the burst's line.

import type { Step } from "./steps";
import { shotIds } from "./tool-results";

export type Seen = { kind: "shot"; id: number; name: string } | { kind: "video"; path: string };

/** The most shown on one line; the newest stay. */
export const MAX_SEEN = 8;

const EXT = "\\.(?:mp4|mov|m4v|webm|mkv|avi)";
/** A video's path in a command: quoted (spaces and all), or a bare word. */
const VIDEO = new RegExp(`'([^']*${EXT})'|"([^"]*${EXT})"|(?:^|[\\s=])([^\\s'"=;|&()]+${EXT})(?=$|[\\s;|&)])`, "gi");

/** A step's picture is named by the file it read, else by what took it. */
export function shotName(step: Step): string {
  const path = step.use?.call?.paths?.[0];
  if (path) return path.slice(path.lastIndexOf("/") + 1);
  return step.use?.name.includes("simulator") ? "Simulator screenshot" : "Screenshot";
}

/** Shell text the command expands as it runs (`$v`, `${n}`, `$(date)`, a glob): not yet a file's name. */
const EXPANDS = /\$\{[^}]*\}|\$\([^)]*\)|\$\w+|`[^`]*`|[*?]/g;
const expands = (text: string) => text.search(EXPANDS) >= 0;

/**
 * The names of the files a command's video name with shell text in it
 * (`out/n${n}.mp4`) became, as the command's output printed them; none
 * when it printed none (owner, 2026-12-08: "$v.mp4" is no name).
 */
function expanded(pattern: string, output: string): string[] {
  const slash = pattern.lastIndexOf("/");
  const dir = pattern.slice(0, slash + 1);
  const base = pattern.slice(slash + 1);
  const literal = (text: string) => text.replace(/[.+^$()|[\]{}\\]/g, "\\$&");
  let source = "";
  let at = 0;
  for (const m of base.matchAll(EXPANDS)) {
    source += `${literal(base.slice(at, m.index))}[^\\s'"/=]*`;
    at = m.index + m[0].length;
  }
  source += literal(base.slice(at));
  const found = new RegExp(`(?<![^\\s'"=:(])((?:[^\\s'"=:]*/)?)(${source})(?=$|[\\s'",;:)])`, "g");
  const out: string[] = [];
  for (const m of output.matchAll(found)) {
    const [, folder = "", name = ""] = m;
    if (expands(name)) continue;
    // A bare name lives where the command wrote it, when that folder is plain text.
    const path = folder || (expands(dir) ? null : dir);
    if (path === null) continue;
    out.push(`${path}${name}`);
  }
  return out;
}

/** The video files a step names: the one it read, or those its command wrote, by their real names. */
function videos(step: Step): string[] {
  const input = (step.use?.input ?? {}) as Record<string, unknown>;
  const text = [step.use?.call?.paths?.[0], input.command].filter((t): t is string => typeof t === "string").join(" ");
  return [...text.matchAll(VIDEO)].flatMap((m) => {
    const path = (m[1] ?? m[2] ?? m[3]) as string;
    return expands(path) ? expanded(path, step.result?.output ?? "") : [path];
  });
}

/** Everything the agent looked at in `steps`, in order, each once: `seenIn` without its cap, for paging through them. */
export function allSeen(steps: Step[]): Seen[] {
  const out: Seen[] = [];
  const known = new Set<string>();
  for (const step of steps) {
    if (!step.use || !step.result || step.result.is_error) continue;
    for (const id of shotIds(step.use.name, step.result.output)) {
      if (known.has(`shot ${id}`)) continue;
      known.add(`shot ${id}`);
      out.push({ kind: "shot", id, name: shotName(step) });
    }
    for (const path of videos(step)) {
      if (known.has(`video ${path}`)) continue;
      known.add(`video ${path}`);
      out.push({ kind: "video", path });
    }
  }
  return out;
}

export function seenIn(steps: Step[]): Seen[] {
  return allSeen(steps).slice(-MAX_SEEN);
}

/** The key an item is known by in the conversation's list of what the agent looked at. */
export const seenKey = (item: Seen): string => (item.kind === "shot" ? `s${item.id}` : `v${item.path}`);
