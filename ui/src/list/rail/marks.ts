// What the project rail says of each project and group (owner's left-panel
// design, 2026-12-11; docs/specs/project-rail.md): a number only for what
// waits for the person's answer, a dot without a number for a result ready to
// look at, nothing at all for work going on. Projects with nothing to say sit
// in one "+N" tile. Pure: the window's one sources are read by the caller.

import type { Group, Project, ProjectId } from "../../lib/protocol";
import type { Need } from "../../needs/queue";
import type { Arranged } from "../../shell/project-groups.svelte";

/** A project's or a group's mark on the rail. */
export type RailMark = {
  /** Tasks something waits in for the person's answer, and the Coordinator's proposals that wait for Start. */
  waits: number;
  /** A result waits to be looked at (Keep or Discard). */
  ready: boolean;
};

export const NO_MARK: RailMark = { waits: 0, ready: false };

/**
 * `needs` are the project's entries of the one Needs you list (ADR 0022):
 * each task counts once, whatever waits in it; a result to review is the dot.
 */
export function railMark(needs: readonly Need[], proposals: number): RailMark {
  const asks = new Set(needs.filter((n) => n.kind !== "review").map((n) => n.lead));
  return { waits: asks.size + proposals, ready: needs.some((n) => n.kind === "review") };
}

/** A group's mark: its projects' waits added up, the dot when any has one. */
export function sumMarks(marks: readonly RailMark[]): RailMark {
  return { waits: marks.reduce((n, m) => n + m.waits, 0), ready: marks.some((m) => m.ready) };
}

/** What a mark says, for a button's name and tooltip: "2 need you", "ready to review", or nothing. */
export function markWords(mark: RailMark): string {
  if (mark.waits > 0) return `${mark.waits} ${mark.waits === 1 ? "needs" : "need"} you`;
  return mark.ready ? "ready to review" : "";
}

export type RailItem = { kind: "project"; project: Project } | { kind: "group"; group: Group; projects: Project[] };

/**
 * Where each open project stands on the rail: a group is always a frame with
 * all its projects; a project in no group stands on its own while anything
 * goes on in it, or while it is the window's, and else waits in the "+N"
 * tile (`tucked`, by name). Nothing is sorted on the rail: groups and
 * projects keep the order they were opened or dragged in.
 */
export function railItems(
  arranged: readonly Arranged[],
  quiet: (id: ProjectId) => boolean,
  current: ProjectId | null,
): { shown: RailItem[]; tucked: Project[] } {
  const shown: RailItem[] = [];
  const tucked: Project[] = [];
  for (const item of arranged) {
    if (item.kind === "group") shown.push(item);
    else if (item.project.id === current || !quiet(item.project.id)) shown.push(item);
    else tucked.push(item.project);
  }
  return { shown, tucked: byName(tucked) };
}

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/** Projects by name, the "+N" list's one order. */
function byName<T extends { name: string }>(list: readonly T[]): T[] {
  return [...list].sort((a, b) => names.compare(a.name, b.name));
}

/** The projects the rail draws in order, groups opened out: Mod+1…9 and the arrow keys walk them. */
export function railOrder(items: readonly RailItem[]): Project[] {
  return items.flatMap((item) => (item.kind === "group" ? item.projects : [item.project]));
}
