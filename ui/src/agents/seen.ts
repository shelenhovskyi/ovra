// What the agent looked at in a burst of steps (owner, 2026-12-08: "the
// pictures get lost among the commands"): the pictures Ovra kept for the
// person (`shotIds`), and the videos it read or ran a command on, in order,
// for the thumbnails on the burst's line.

import type { Step } from "./steps";
import { shotIds } from "./tool-results";

/** `caption`: a picture the agent showed the person (`show_image`), in its words. */
export type Seen = { kind: "shot"; id: number; name: string; caption?: string } | { kind: "video"; path: string };

/** The caption of a picture the agent showed the person on purpose (`show_image`); none for one it only looked at. */
function captionOf(step: Step): string | undefined {
  if (!step.use?.name.endsWith("show_image")) return undefined;
  const caption = (step.use.input as { caption?: unknown } | null)?.caption;
  return typeof caption === "string" && caption.trim() ? caption.trim() : undefined;
}

/** The pictures the agent showed the person on purpose in `steps`, in order: they go with its next answer. */
export function shownIn(steps: Step[]): (Seen & { kind: "shot"; caption: string })[] {
  return allSeen(steps).filter((s): s is Seen & { kind: "shot"; caption: string } => s.kind === "shot" && !!s.caption);
}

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
  const RUN = `[^\\s'"/=]*`;
  const literal = (text: string) => text.replace(/[.+^$()|[\]{}\\]/g, "\\$&");
  // Expansions side by side are one run of name characters, so a long word cannot make it backtrack.
  const source = base
    .split(EXPANDS)
    .map(literal)
    .reduce((all, part, n) => (n === 0 || all.endsWith(RUN) ? `${all}${part}` : `${all}${RUN}${part}`), "");
  const name = new RegExp(`^(${source})$`);
  const out: string[] = [];
  // The output's last words, each a path or a name; a long one (a base64 line) is no file's name.
  for (const word of output.slice(-65536).split(/[\s'"=,;:()]+/)) {
    if (word.length > 512) continue;
    const cut = word.lastIndexOf("/");
    const found = name.exec(word.slice(cut + 1))?.[1];
    if (!found || expands(found)) continue;
    // A bare name lives where the command wrote it, when that folder is plain text.
    const folder = cut >= 0 ? word.slice(0, cut + 1) : expands(dir) ? null : dir;
    if (folder !== null) out.push(`${folder}${found}`);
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
      const caption = captionOf(step);
      out.push({ kind: "shot", id, name: caption ?? shotName(step), ...(caption ? { caption } : {}) });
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
