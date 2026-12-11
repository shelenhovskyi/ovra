// The order of the list's blocks (docs/specs/project-groups.md, "Order"): the
// person's own, set by dragging, or by one key. Only the blocks move: a
// group's projects keep the group's order.

import type { ProjectId, SessionInfo } from "../lib/protocol";
import type { ProjectSort } from "../shell/open-projects.svelte";
import type { Arranged } from "../shell/project-groups.svelte";

export const SORTS: { sort: ProjectSort; label: string }[] = [
  { sort: "manual", label: "Manually (drag to reorder)" },
  { sort: "recent", label: "By recent activity" },
  { sort: "name", label: "By name" },
];

/** A block's key, as the list keys it. */
export function blockKey(item: Arranged): string {
  return item.kind === "group" ? item.group.id : item.project.id;
}

function projectsOf(item: Arranged): ProjectId[] {
  return item.kind === "group" ? item.projects.map((p) => p.id) : [item.project.id];
}

const names = new Intl.Collator(undefined, { numeric: true, sensitivity: "base" });

/**
 * `items` in `sort`'s order; `latest` says when a project last saw work (ms,
 * 0 for never). Equal blocks keep the manual order.
 */
export function sortBlocks(items: Arranged[], sort: ProjectSort, latest: (id: ProjectId) => number): Arranged[] {
  if (sort === "manual") return items;
  if (sort === "name") {
    const name = (item: Arranged) => (item.kind === "group" ? item.group.name : item.project.name);
    return [...items].sort((a, b) => names.compare(name(a), name(b)));
  }
  const newest = new Map(items.map((item) => [blockKey(item), Math.max(0, ...projectsOf(item).map(latest))]));
  return [...items].sort((a, b) => (newest.get(blockKey(b)) ?? 0) - (newest.get(blockKey(a)) ?? 0));
}

/** When each project last saw work: the newest status change or start of its tasks. */
export function latestWork(sessions: Iterable<SessionInfo>): Map<ProjectId, number> {
  const out = new Map<ProjectId, number>();
  for (const s of sessions) {
    const at = s.status_since_ms ?? s.started_ms ?? 0;
    if (at > (out.get(s.project) ?? 0)) out.set(s.project, at);
  }
  return out;
}

/**
 * Keeps the blocks where they were drawn (`before`, keys) while the person
 * points at the list: new blocks go to the end, closed ones drop out.
 */
export function keepOrder(items: Arranged[], before: string[]): Arranged[] {
  const at = new Map(before.map((key, i) => [key, i]));
  return [...items].sort((a, b) => (at.get(blockKey(a)) ?? before.length) - (at.get(blockKey(b)) ?? before.length));
}
