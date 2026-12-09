// "Since you left": what turned ready while the phone was put away. The app
// keeps which tasks were ready or over when it was last hidden; on return,
// Needs you names the tasks that turned ready or ended since, and how many
// still work. Nothing new, no line.

import { sinceItems } from "../coordinator/report";
import { awayWords } from "../coordinator/waits";
import type { CoordinatorEntry, ReportItem } from "../lib/protocol";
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

/** The phone's "While you were away" on a Coordinator page: how long, and the tasks done, failed or ready meanwhile. */
export type AwayBlock = { words: string; done: ReportItem[]; from: number; to: number; before: number | null };

/**
 * The same block the computer shows after a break (round 13, 3A), from when the phone was put away (`seen.at`) to
 * when it came back (`back`): each task once, before the first line written meanwhile (none: at the end). Null for
 * a short break or one with nothing done.
 */
export function awayBlock(entries: readonly CoordinatorEntry[], seen: Seen | null, back: number): AwayBlock | null {
  if (!seen) return null;
  const words = awayWords(back - seen.at);
  const done = sinceItems(entries, seen.at, back);
  if (!words || done.length === 0) return null;
  const before = entries.find((e) => e.at_ms >= seen.at)?.id ?? null;
  return { words, done, from: seen.at, to: back, before };
}

/** Whether `entry` is a report written meanwhile whose every task the block names: said there once. */
export function inAway(entry: CoordinatorEntry, away: AwayBlock | null): boolean {
  if (!away || entry.kind !== "report" || entry.at_ms < away.from || entry.at_ms > away.to) return false;
  const named = new Set(away.done.map((item) => item.session));
  return entry.items.every((item) => named.has(item.session));
}
