// The side beside the centre (docs/specs/redesign-list.md, SD): which tabs a
// selection has, the "Changes N" count the task header shows, and the
// window's side kept across reloads.

import type { Word } from "../kit/status";
import type { ReviewItem, SessionId } from "../lib/protocol";
import { taskItems, taskReview } from "../review/model";
import type { IconName } from "../shell/icons";
import type { Selected, Side, SideTab } from "../shell/workspace.svelte";

/** The side's tabs: an icon each; the open one also shows its name. */
export const TABS: { id: SideTab; label: string; icon: IconName }[] = [
  { id: "parts", label: "Parts", icon: "agent" },
  { id: "changes", label: "Changes", icon: "changes" },
  { id: "files", label: "Files", icon: "files" },
  { id: "terminal", label: "Terminal", icon: "terminal" },
  { id: "preview", label: "Preview", icon: "monitor" },
  { id: "simulator", label: "Simulator", icon: "phone" },
  { id: "logs", label: "Logs", icon: "text" },
  { id: "data", label: "Data", icon: "database" },
  { id: "activity", label: "Activity", icon: "activity" },
  { id: "monitor", label: "Monitor", icon: "gauge" },
];

/**
 * The Coordinator page has no task of its own: its side shows the project, without Activity. Parts only for a
 * task that has parts (docs/specs/several-projects.md, S3); Simulator only where `simulator` says
 * (simulator/model.ts, `showsTab`). Monitor only with Resource usage on (`monitor`): the owner wants usage on request.
 * Logs only once something writes them (`logs`, docs/specs/logs.md). Data only where the work dir has a
 * database (`data`, docs/specs/databases.md).
 */
export function sideTabs(
  selected: Selected,
  simulator = false,
  parts = false,
  monitor = false,
  logs = false,
  data = false,
): typeof TABS {
  return TABS.filter(
    (t) =>
      (t.id !== "activity" || selected !== "coordinator") &&
      (t.id !== "monitor" || monitor) &&
      (t.id !== "logs" || logs) &&
      (t.id !== "data" || data) &&
      (t.id !== "simulator" || simulator) &&
      (t.id !== "parts" || (parts && selected !== "coordinator")),
  );
}

/**
 * The tabs the strip shows: those of `available` the person did not hide, plus the open one even when
 * hidden (an agent opened Preview, a command opened Terminal). Never none: hiding every tab of this
 * place leaves Changes, which every place has.
 */
export function shownTabs<T extends { id: SideTab }>(
  available: readonly T[],
  hidden: readonly SideTab[],
  open: SideTab,
): T[] {
  const shown = available.filter((t) => t.id === open || !hidden.includes(t.id));
  return shown.length > 0 ? shown : available.filter((t) => t.id === "changes");
}

/** The strip's menu: each tab of this place, checked when shown. The last shown one cannot be unchecked. */
export function tabChoices(
  available: readonly { id: SideTab; label: string }[],
  hidden: readonly SideTab[],
): { id: SideTab; label: string; shown: boolean; locked: boolean }[] {
  const shown = available.filter((t) => !hidden.includes(t.id)).length;
  return available.map((t) => {
    const on = !hidden.includes(t.id);
    return { id: t.id, label: t.label, shown: on, locked: on && shown <= 1 };
  });
}

/** Whether the side shows the project's terminals (its Terminal tab, on the project): their one place. */
export function showsTerminal(side: Side, selected: Selected): boolean {
  return side.open && side.tab === "terminal" && (side.scope === "project" || selected === "coordinator");
}

/** The sessions of a task (itself, then its parts) that have changes to review, in that order. */
export function changedSessions(task: readonly SessionId[], items: readonly ReviewItem[]): SessionId[] {
  return task.filter((session) => taskItems(session, items).length > 0);
}

/** How many files the task and its parts changed, for its "Changes N" button; 0 hides the number. */
export function changeCount(task: readonly SessionId[], items: readonly ReviewItem[]): number {
  return task.reduce((sum, session) => sum + taskReview(taskItems(session, items), (i) => i.project).files.length, 0);
}

const KEY = "ovra.side";

function store(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

const WIDTHS = ["side", "half", "full"];
const SCOPES = ["task", "project"];

function isSide(value: unknown): value is Omit<Side, "width"> & { width: string } {
  if (typeof value !== "object" || value === null) return false;
  const s = value as Record<string, unknown>;
  return (
    typeof s.open === "boolean" &&
    TABS.some((t) => t.id === s.tab) &&
    SCOPES.includes(s.scope as string) &&
    WIDTHS.includes(s.width as string)
  );
}

/** The window's side as an earlier sitting left it; null when nothing readable was kept. */
export function loadSide(): Side | null {
  try {
    const raw: unknown = JSON.parse(store()?.getItem(KEY) ?? "null");
    // "half" was a width once; it is the side beside the conversation now.
    return isSide(raw)
      ? { open: raw.open, tab: raw.tab, scope: raw.scope, width: raw.width === "full" ? "full" : "side" }
      : null;
  } catch {
    return null;
  }
}

/** Keeps the window's side for the next sitting. */
export function saveSide(side: Side): void {
  try {
    store()?.setItem(KEY, JSON.stringify(side));
  } catch {
    // A full or blocked store only loses the memory.
  }
}

/** A part with one of these words is finished and needs nothing from the person. */
const DONE: ReadonlySet<Word> = new Set<Word>(["kept", "discarded", "no-changes"]);

/**
 * The Parts tab's chips: the parts still at work or waiting for the person, then one "N done" chip that
 * holds the finished ones and lists them after it when opened. The part being shown stays in front.
 */
export function foldParts(
  parts: readonly SessionId[],
  wordOf: (id: SessionId) => Word,
  talking: SessionId | null,
): { live: SessionId[]; done: SessionId[] } {
  const live: SessionId[] = [];
  const done: SessionId[] = [];
  for (const id of parts) (id !== talking && DONE.has(wordOf(id)) ? done : live).push(id);
  return { live, done };
}

/** The part the Parts tab opens on: the first that waits for the person, else the first still at work. */
export function firstPart(
  parts: readonly SessionId[],
  wordOf: (id: SessionId) => Word,
  waits: (id: SessionId) => boolean,
): SessionId | null {
  return parts.find(waits) ?? parts.find((id) => !DONE.has(wordOf(id))) ?? parts[0] ?? null;
}
