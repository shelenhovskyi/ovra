// The side's Logs tab (docs/specs/logs.md): the task's or project's lines as
// the core numbers them, kept up to a cap, shown by source and level.

import type { LogEntry, LogSource, LogsPage } from "../lib/protocol";

/** Lines the tab keeps; older ones go as new ones come. */
const KEPT = 2000;

/** `kept` with `page`'s entries after it, at most `cap`; entries already kept are not added twice. */
export function addPage(kept: readonly LogEntry[], page: LogsPage, cap = KEPT): LogEntry[] {
  const last = kept.at(-1)?.n ?? 0;
  const merged = [...kept, ...page.entries.filter((e) => e.n > last)];
  return merged.length > cap ? merged.slice(merged.length - cap) : merged;
}

/** What the tab shows: one source's lines or all, errors only or all. */
export function shownLines(entries: readonly LogEntry[], source: string | null, errorsOnly: boolean): LogEntry[] {
  return entries.filter((e) => (source === null || e.source === source) && (!errorsOnly || e.level === "error"));
}

/** A source's name for people; an unknown one shows its id. */
export function sourceName(sources: readonly LogSource[], id: string): string {
  return sources.find((s) => s.id === id)?.label ?? id;
}

/** The time of a line, hours to seconds, in the person's time zone. */
export function timeOf(atMs: number): string {
  const at = new Date(atMs);
  const two = (n: number) => String(n).padStart(2, "0");
  return `${two(at.getHours())}:${two(at.getMinutes())}:${two(at.getSeconds())}`;
}

/** What "Ask the agent to fix" puts in the reply box for an error line. */
export function askText(entry: LogEntry, name: string): string {
  const line = entry.text.length > 300 ? `${entry.text.slice(0, 300)}…` : entry.text;
  return `Fix this error from ${name} (log line ${entry.n}, logs_read):\n${line}`;
}
