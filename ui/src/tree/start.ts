// Words and paths for the start screen: a short path and when each recent
// project was last opened, and folder paths for choosing a folder.

import type { CloneStage } from "../lib/protocol";

/** `root` with the home folder as `~`, guessed from the usual places (the UI does not know the OS). */
export function shortPath(root: string): string {
  const home = /^(\/home\/[^/]+|\/Users\/[^/]+|\/root|[A-Za-z]:\\Users\\[^\\]+)(?=$|[/\\])/.exec(root);
  return home ? `~${root.slice(home[0].length)}` : root;
}

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

/** "Just now", "5 min ago", "2h ago", "Yesterday", "3 days ago", then the date; empty when never opened. */
export function openedAgo(ms: number | null, now: number): string {
  if (ms === null) return "";
  const ago = Math.max(0, now - ms);
  if (ago < MINUTE) return "Just now";
  if (ago < HOUR) return `${Math.floor(ago / MINUTE)} min ago`;
  if (ago < DAY) return `${Math.floor(ago / HOUR)}h ago`;
  if (ago < 2 * DAY) return "Yesterday";
  if (ago < 7 * DAY) return `${Math.floor(ago / DAY)} days ago`;
  return new Date(ms).toLocaleDateString("en", { month: "short", day: "numeric" });
}

/** The folder `name` inside `dir`, with the separator `dir` uses (a Windows path has `\`). */
export function childPath(dir: string, name: string): string {
  const sep = dir.includes("\\") && !dir.includes("/") ? "\\" : "/";
  return dir.endsWith(sep) ? `${dir}${name}` : `${dir}${sep}${name}`;
}

/**
 * The folder name a repository address suggests: its last part without `.git`,
 * as `git clone` picks it; empty when there is none yet.
 */
export function repoFolder(url: string): string {
  const path = url
    .trim()
    .replace(/[?#].*$/, "")
    .replace(/[/\\]+$/, "");
  const last = path.split(/[/\\:]/).pop() ?? "";
  const name = last.replace(/\.git$/i, "");
  return /^[^.\s][^\s]*$/.test(name) && !path.endsWith(":") ? name : "";
}

/** What a clone does now, in a few words. */
export function cloneStageText(stage: CloneStage): string {
  switch (stage) {
    case "connecting":
      return "Connecting…";
    case "receiving":
      return "Downloading";
    case "resolving":
      return "Unpacking";
    case "checking_out":
      return "Writing files";
  }
}
