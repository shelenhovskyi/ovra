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

/** The video files a step names: the one it read, or those in its command. */
function videos(step: Step): string[] {
  const input = (step.use?.input ?? {}) as Record<string, unknown>;
  const text = [step.use?.call?.paths?.[0], input.command].filter((t): t is string => typeof t === "string").join(" ");
  return [...text.matchAll(VIDEO)].map((m) => (m[1] ?? m[2] ?? m[3]) as string);
}

export function seenIn(steps: Step[]): Seen[] {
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
  return out.slice(-MAX_SEEN);
}
