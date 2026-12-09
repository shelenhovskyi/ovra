// "Since you left": what turned ready while the phone was put away. The app
// keeps which tasks were ready or over when it was last hidden; on return,
// Needs you names the tasks that turned ready or ended since, and how many
// still work. Nothing new, no line.

import type { PhoneTask } from "./tasks";

export type Seen = { at: number; ready: string[]; over: string[] };

const KEY = "ovra.phone.seen";
const OVER = new Set(["kept", "discarded", "no-changes", "stopped", "failed", "check-failed", "setup-failed"]);
/** Over, but not well: said as "failed", not "ended" (round 13). */
const FAILED = new Set(["failed", "check-failed", "setup-failed"]);

export function seenNow(tasks: readonly PhoneTask[], at: number): Seen {
  return {
    at,
    ready: tasks.filter((t) => t.word === "ready-for-review").map((t) => t.lead),
    over: tasks.filter((t) => OVER.has(t.word)).map((t) => t.lead),
  };
}

/** The line's words, or null when nothing turned ready or ended since. */
export function sinceLeft(seen: Seen | null, tasks: readonly PhoneTask[], now: number): string | null {
  if (!seen) return null;
  const then = { ready: new Set(seen.ready), over: new Set(seen.over) };
  const ready = tasks.filter((t) => t.word === "ready-for-review" && !then.ready.has(t.lead)).length;
  const news = tasks.filter((t) => OVER.has(t.word) && !then.over.has(t.lead));
  const failed = news.filter((t) => FAILED.has(t.word)).length;
  const over = news.length - failed;
  if (ready + over + failed === 0) return null;
  const working = tasks.filter((t) => t.word === "working").length;
  const minutes = Math.max(1, Math.round((now - seen.at) / 60_000));
  const away = minutes < 60 ? `${minutes} min` : `${Math.round(minutes / 60)} h`;
  const parts = [
    ready ? `${ready} ready` : "",
    failed ? `${failed} failed` : "",
    over ? `${over} ended` : "",
    working ? `${working} working` : "",
  ].filter(Boolean);
  return `Since you left (${away}): ${parts.join(", ")}`;
}

export function loadSeen(storage: Pick<Storage, "getItem"> = localStorage): Seen | null {
  try {
    const seen = JSON.parse(storage.getItem(KEY) ?? "null") as Seen | null;
    return seen && typeof seen.at === "number" && Array.isArray(seen.ready) && Array.isArray(seen.over) ? seen : null;
  } catch {
    return null;
  }
}

export function saveSeen(seen: Seen, storage: Pick<Storage, "setItem"> = localStorage): void {
  try {
    storage.setItem(KEY, JSON.stringify(seen));
  } catch {
    // Private browsing without storage: the line just never shows.
  }
}
