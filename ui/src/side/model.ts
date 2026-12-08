// The side beside the centre (docs/specs/redesign-list.md, SD): which tabs a
// selection has, the "Changes N" count the task header shows, and the
// window's side kept across reloads.

import type { Needs, Word } from "../kit/status";
import { span } from "../kit/time";
import type { ReviewItem, SessionId } from "../lib/protocol";
import { askLines } from "../needs/ask";
import type { Need } from "../needs/queue";
import { askLine, rowText } from "../needs/rows";
import { taskItems, taskReview } from "../review/model";
import type { IconName } from "../shell/icons";
import type { Selected, Side, SideTab } from "../shell/workspace.svelte";

/** Every tab the side has, for reading a kept side back. */
const TABS: readonly SideTab[] = [
  "parts",
  "changes",
  "files",
  "terminal",
  "preview",
  "simulator",
  "logs",
  "data",
  "activity",
  "monitor",
];

/**
 * One button on the side's rail: which tab it opens and whose (`scope`). The
 * rail says whose by where a button sits, so the side needs no Task | Project
 * switch (owner's variant C, 2026-12-06): the task's group first, then the
 * project's under a line. The task's own files are its Changes, and its
 * terminal is its agents' Commands, so Files and Terminal are the project's.
 */
export type RailItem = {
  id: RailId;
  label: string;
  icon: IconName;
  tab: SideTab;
  scope: "task" | "project";
};
export type RailId =
  | "parts"
  | "changes"
  | "commands"
  | "preview"
  | "logs"
  | "data"
  | "activity"
  | "monitor"
  | "files"
  | "git"
  | "terminal"
  | "simulator";

const ITEM: Record<RailId, Omit<RailItem, "id" | "scope">> = {
  parts: { label: "Agents", icon: "agent", tab: "parts" },
  changes: { label: "Changes", icon: "changes", tab: "changes" },
  commands: { label: "Commands", icon: "commands", tab: "terminal" },
  preview: { label: "Preview", icon: "monitor", tab: "preview" },
  logs: { label: "Logs", icon: "text", tab: "logs" },
  data: { label: "Data", icon: "database", tab: "data" },
  activity: { label: "Activity", icon: "activity", tab: "activity" },
  monitor: { label: "Monitor", icon: "gauge", tab: "monitor" },
  files: { label: "Files", icon: "files", tab: "files" },
  git: { label: "Git", icon: "branch", tab: "changes" },
  terminal: { label: "Terminal", icon: "terminal", tab: "terminal" },
  simulator: { label: "Simulator", icon: "phone", tab: "simulator" },
};

const item = (id: RailId, scope: "task" | "project"): RailItem => ({ id, scope, ...ITEM[id] });

/**
 * The rail's two groups. A task's group holds what follows the task (its
 * parts, changes, commands, preview, logs, what it did, what it uses); the
 * project's group what is the project's whatever is open. On the Coordinator
 * page there is no task: Preview, Logs and Monitor show the project's, in its
 * group. Parts only for a task that has parts (docs/specs/several-projects.md,
 * S3); Simulator only where `simulator` says (simulator/model.ts, `showsTab`);
 * Monitor only with Resource usage on or a profiled run (`monitor`): the owner wants usage on
 * request; Logs only once something writes them (`logs`, docs/specs/logs.md);
 * Data only where the work dir has a database (`data`, docs/specs/databases.md).
 */
export function railItems(
  selected: Selected,
  { simulator = false, parts = false, monitor = false, logs = false, data = false } = {},
): { task: RailItem[]; project: RailItem[] } {
  const shown = (id: RailId): boolean =>
    (id !== "parts" || parts) &&
    (id !== "simulator" || simulator) &&
    (id !== "monitor" || monitor) &&
    (id !== "logs" || logs) &&
    (id !== "data" || data);
  const follows: RailId[] = ["preview", "logs", "data", "monitor"];
  if (selected === "coordinator") {
    const project: RailId[] = ["files", "git", "terminal", ...follows.slice(0, 1), "simulator", ...follows.slice(1)];
    return { task: [], project: project.filter(shown).map((id) => item(id, "project")) };
  }
  const task: RailId[] = ["parts", "changes", "commands", "preview", "logs", "data", "activity", "monitor"];
  const project: RailId[] = ["files", "git", "terminal", "simulator"];
  return {
    task: task.filter(shown).map((id) => item(id, "task")),
    project: project.filter(shown).map((id) => item(id, "project")),
  };
}

/** The rail button the side shows: the one for its tab and scope, else the one for its tab. */
export function railShown(items: readonly RailItem[], tab: SideTab, scope: "task" | "project"): RailItem | null {
  return items.find((i) => i.tab === tab && i.scope === scope) ?? items.find((i) => i.tab === tab) ?? null;
}

/**
 * The rail's buttons that show: those of `available` the person did not hide, plus the open one even when
 * hidden (an agent opened Preview, a command opened Terminal). Never none: hiding every one of this
 * place leaves the first.
 */
export function shownTabs<T extends { id: RailId }>(
  available: readonly T[],
  hidden: readonly RailId[],
  open: RailId | null,
): T[] {
  const shown = available.filter((t) => t.id === open || !hidden.includes(t.id));
  return shown.length > 0 ? shown : available.slice(0, 1);
}

/** The rail's menu: each button of this place, checked when shown. The last shown one cannot be unchecked. */
export function tabChoices(
  available: readonly { id: RailId; label: string }[],
  hidden: readonly RailId[],
): { id: RailId; label: string; shown: boolean; locked: boolean }[] {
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
    TABS.includes(s.tab as SideTab) &&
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

const WAITS: ReadonlySet<Word> = new Set<Word>(["asks-you", "wants-approval", "ready-for-review"]);
const AT_WORK: ReadonlySet<Word> = new Set<Word>(["working", "background"]);

/**
 * The one mark on the rail's Agents button (owner picked A, 2026-12-08), the most urgent first: a warm dot
 * when something of an agent waits for the person, a red one when a failure is theirs to act on, else how
 * many work now; none once all are finished or stopped. It goes by the Needs you list (`needs`), as the
 * person's list does: a part's failure its coordinator handles, or a result held back while the task
 * still works, is not the person's and marks nothing.
 */
export type RailMark = { kind: "waits" } | { kind: "failed" } | { kind: "working"; count: number };

export function railMark(agents: readonly { word: Word; needs: Needs | null }[]): RailMark | null {
  if (agents.some((a) => a.needs !== null && a.needs !== "failed")) return { kind: "waits" };
  if (agents.some((a) => a.needs === "failed")) return { kind: "failed" };
  const count = agents.filter((a) => AT_WORK.has(a.word)).length;
  return count > 0 ? { kind: "working", count } : null;
}

/** The mark read out after the button's name. */
export function railMarkText(mark: RailMark): string {
  switch (mark.kind) {
    case "waits":
      return "an agent waits for you";
    case "failed":
      return "an agent failed";
    case "working":
      return mark.count === 1 ? "1 agent working" : `${mark.count} agents working`;
  }
}

/** What an agent's row says under its name; `warm` when it is the person's to answer or a sign of trouble. */
export type PartLine = { text: string; warm: boolean };

/**
 * An agent row's second line, in words Ovra already says elsewhere: what waits of it (the question, the
 * command it asks to run, the failure), else why it may be stuck, else what it does now and for how
 * long, else since when it stopped or finished. `step` is the task's live line for it (`nowLine`),
 * `stuck` its stuck hint (`stuckLine`), `since` when it got its state; null when there is nothing to add.
 */
export function partLine({
  word,
  need,
  step,
  stuck,
  since,
  now,
}: {
  word: Word;
  need: Need | null;
  step: string | null;
  stuck: string | null;
  since: number | null;
  now: number;
}): PartLine | null {
  if (need) {
    const warm = need.kind === "approval" || need.kind === "question";
    // The word beside it already says Asks you, Wants approval or Check failed: the line adds only what.
    switch (need.what) {
      case "question":
        return need.entry.body.kind === "question" ? { text: askLines(need.entry.body).title, warm } : null;
      case "plan":
        return null;
      case "check":
        return need.review.check?.command ? { text: need.review.check.command, warm } : null;
      case "tool":
      case "site":
        return { text: askLine(need).line, warm };
      default:
        return { text: rowText(need).line, warm };
    }
  }
  const took = since === null ? null : now - since;
  if (AT_WORK.has(word)) {
    if (stuck) return { text: stuck, warm: true };
    const parts = [word === "working" ? step : null, took !== null && took >= 60_000 ? span(took) : null];
    const text = parts.filter((p): p is string => !!p).join(" · ");
    return text ? { text, warm: false } : null;
  }
  if (took === null || WAITS.has(word) || word === "queued" || word === "waits-for-plan" || word === "tries-again")
    return null;
  return { text: took < 60_000 ? "Just now" : `${span(took)} ago`, warm: false };
}
