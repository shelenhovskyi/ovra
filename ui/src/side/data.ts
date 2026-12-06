// The side's Data tab (docs/specs/databases.md): the work dir's databases,
// what agents and the person ran on them, and the snapshots Undo puts back.

import type { DbEntry, DbInfo, DbRows, DbSnapshot } from "../lib/protocol";

/** Rows a result table shows before "N more". */
export const SHOWN_ROWS = 20;

/** A database's name in the tab: the file for SQLite, else its URL without the password. */
export function dbName(dbs: readonly DbInfo[], id: string): string {
  return dbs.find((d) => d.id === id)?.display ?? id;
}

/** The line under a statement that has no table: rows changed, or done. */
export function resultLine(rows: DbRows | undefined): string | null {
  if (!rows || rows.columns.length > 0) return null;
  if (rows.changed === undefined) return "Done";
  return rows.changed === 1 ? "1 row changed" : `${rows.changed} rows changed`;
}

/** What a snapshot or restore line says. */
export function snapshotText(entry: DbEntry, snapshots: readonly DbSnapshot[]): string {
  if (entry.action === "restore") return `Restored: ${entry.text}`;
  const auto = snapshots.find((s) => s.id === entry.snapshot)?.auto;
  return auto ? "Snapshot before a schema change" : entry.text;
}

/** Whether a line has Undo: a snapshot that is still kept. */
export function canUndo(entry: DbEntry, snapshots: readonly DbSnapshot[]): boolean {
  return entry.action === "snapshot" && !entry.error && snapshots.some((s) => s.id === entry.snapshot);
}

/** A table cell: NULL shows as NULL, long text is cut. */
export function cell(value: string | null): string {
  if (value === null) return "NULL";
  return value.length > 200 ? `${value.slice(0, 200)}…` : value;
}
