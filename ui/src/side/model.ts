// The side beside the centre (docs/specs/redesign-list.md, SD): which tabs a
// selection has, the "Changes N" count the task header shows, and the
// per-selection memory of the side kept across reloads.

import type { ReviewItem, SessionId } from "../lib/protocol";
import { taskItems, taskReview } from "../review/model";
import type { Selected, Side, SideTab } from "../shell/workspace.svelte";

export const TABS: { id: SideTab; label: string }[] = [
  { id: "changes", label: "Changes" },
  { id: "files", label: "Files" },
  { id: "terminal", label: "Terminal" },
  { id: "preview", label: "Preview" },
  { id: "activity", label: "Activity" },
];

/** The Coordinator page has no task of its own: its side shows the project, without Activity. */
export function sideTabs(selected: Selected): typeof TABS {
  return selected === "coordinator" ? TABS.filter((t) => t.id !== "activity") : TABS;
}

/** The sessions of a task (itself, then its parts) that have changes to review, in that order. */
export function changedSessions(task: readonly SessionId[], items: readonly ReviewItem[]): SessionId[] {
  return task.filter((session) => taskItems(session, items).length > 0);
}

/** How many files the task and its parts changed, for its "Changes N" button; 0 hides the number. */
export function changeCount(task: readonly SessionId[], items: readonly ReviewItem[]): number {
  return task.reduce((sum, session) => sum + taskReview(taskItems(session, items), (p) => p).files.length, 0);
}

/** Sides kept across reloads at most; the oldest go first. */
export const KEPT = 50;
const KEY = "ovra.sides";

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

const WIDTHS = ["side", "half", "full"];
const SCOPES = ["task", "project"];

function isSide(value: unknown): value is Side {
  if (typeof value !== "object" || value === null) return false;
  const s = value as Record<string, unknown>;
  return (
    typeof s.open === "boolean" &&
    TABS.some((t) => t.id === s.tab) &&
    SCOPES.includes(s.scope as string) &&
    WIDTHS.includes(s.width as string)
  );
}

/** The kept sides; anything unreadable is dropped. */
export function loadSides(): Record<Selected, Side> {
  try {
    const raw: unknown = JSON.parse(store()?.getItem(KEY) ?? "{}");
    if (typeof raw !== "object" || raw === null) return {};
    return Object.fromEntries(Object.entries(raw).filter(([, s]) => isSide(s))) as Record<Selected, Side>;
  } catch {
    return {};
  }
}

/** Keeps the newest `KEPT` sides (insertion order is the order they were first changed). */
export function saveSides(sides: Record<Selected, Side>): void {
  const kept = Object.fromEntries(Object.entries(sides).slice(-KEPT));
  try {
    store()?.setItem(KEY, JSON.stringify(kept));
  } catch {
    // A full or blocked store only loses the memory.
  }
}
