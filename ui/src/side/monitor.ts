// The side's Monitor tab (opt-in with Settings > Extras > Resource usage):
// what each task or part takes of the computer now (`resources.sample`) and
// what its copy takes on disk (`Worker.disk`), and the whole computer.

import { bytes } from "../agents/resources";
import { diskTotal } from "../agents/worktrees";
import type { Copies, DiskUsage, SessionId, SessionResources, SystemLoad } from "../lib/protocol";

/** One row: memory and CPU while it runs (null otherwise), its copy's size once counted (null without one). */
export type MonitorRow = { id: SessionId; memory: number | null; cpu: number | null; disk: DiskUsage | null };

/** What a group of sessions (a task and its parts, or one part) takes now; null while none of it runs. */
function now(of: readonly (SessionResources | undefined)[]): { memory: number; cpu: number } | null {
  const parts = of
    .flatMap((r) => (r ? [r.agent, r.servers, r.browser] : []))
    .filter((u) => u !== null && u !== undefined);
  if (parts.length === 0) return null;
  return {
    memory: parts.reduce((n, u) => n + u.memory_bytes, 0),
    cpu: parts.reduce((n, u) => n + u.cpu_percent, 0),
  };
}

/** A row for `group` (a task with its parts, or one part alone) under the name of `id`. */
export function row(
  id: SessionId,
  group: readonly SessionId[],
  resources: (id: SessionId) => SessionResources | undefined,
  disk: (id: SessionId) => DiskUsage | null | undefined,
): MonitorRow {
  const use = now(group.map(resources));
  return { id, memory: use?.memory ?? null, cpu: use?.cpu ?? null, disk: diskTotal(group.map(disk)) };
}

/** Rows that take something, the heaviest on memory first, then on disk; the rest keep their order. */
export function busiest(rows: readonly MonitorRow[]): MonitorRow[] {
  return rows
    .filter((r) => r.memory !== null || (r.disk !== null && r.disk.bytes > 0))
    .map((r, at) => ({ r, at }))
    .sort(
      (a, b) =>
        (b.r.memory ?? -1) - (a.r.memory ?? -1) || (b.r.disk?.bytes ?? 0) - (a.r.disk?.bytes ?? 0) || a.at - b.at,
    )
    .map(({ r }) => r);
}

/** `1.2 GB`, or a dash for nothing. */
export function memoryText(r: MonitorRow): string {
  return r.memory === null ? "–" : bytes(r.memory);
}

export function cpuText(r: MonitorRow): string {
  return r.cpu === null ? "–" : `${r.cpu}%`;
}

/** `340 MB` when exact, `≤ 340 MB` where cloned files count in full, `> 2 GB` for one cut short; a dash without a copy. */
export function diskText(d: DiskUsage | null): string {
  if (!d) return "–";
  if (!d.complete) return `> ${bytes(d.bytes)}`;
  return `${d.exact ? "" : "≤ "}${bytes(d.bytes)}`;
}

/** `9.6 of 16 GB · 35% CPU`: memory in use of all there is, and how busy all cores are. */
export function computerText(s: SystemLoad): string {
  const used = Math.max(0, s.memory_total_bytes - s.memory_available_bytes);
  const total = bytes(s.memory_total_bytes);
  const unit = total.split(" ")[1];
  const usedText = bytes(used);
  const sameUnit = usedText.endsWith(` ${unit}`);
  return `${sameUnit ? usedText.split(" ")[0] : usedText} of ${total} · ${s.cpu_percent}% CPU`;
}

/**
 * What Clean up did, from the counts before and after: `Freed 6.4 GB`, or
 * why nothing went. A copy left after it belongs to a stopped task whose
 * work waits for Keep or Discard.
 */
export function cleanedText(before: Copies | null, after: Copies): string {
  const freed = (before?.disk?.bytes ?? 0) - (after.disk?.bytes ?? 0);
  const waits =
    after.stopped === 0
      ? ""
      : after.stopped === 1
        ? "1 stopped task keeps its copy until you keep or discard its work"
        : `${after.stopped} stopped tasks keep their copies until you keep or discard their work`;
  if (freed >= 2 ** 20) return waits ? `Freed ${bytes(freed)}. ${waits}.` : `Freed ${bytes(freed)}.`;
  return waits ? `Nothing to free: ${waits}.` : "Nothing to free.";
}
