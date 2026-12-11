// The projects open in the window (docs/specs/several-projects.md): each is a
// block in the list, in the order it was opened. The window's own project
// (`workspace.project`) is one of them, the one of what is open. Kept in the
// page's storage with each block's fold, so a reload shows the same blocks.

import type { Project, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import type { Workspace } from "./workspace.svelte";

const KEY = "ovra.projects";
const FOLDED_KEY = "ovra.projects.folded";
const HUES_KEY = "ovra.projects.hues";
const SORT_KEY = "ovra.projects.sort";

/** How the list orders its blocks: as dragged, newest work first, or by name (`list/sort.ts`). */
export type ProjectSort = "manual" | "recent" | "name";

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function readIds(store: Storage | null, key: string): ProjectId[] {
  try {
    const value: unknown = JSON.parse(store?.getItem(key) ?? "[]");
    return Array.isArray(value) ? value.filter((id): id is ProjectId => typeof id === "string") : [];
  } catch {
    return [];
  }
}

export class OpenProjects {
  /** The open projects, in the order they were opened. */
  list = $state<Project[]>([]);
  /** How the list orders the blocks; `list` keeps the manual order under any (`list/sort.ts`). */
  sort = $state<ProjectSort>("manual");
  /** The blocks the person folded. */
  folded = $state<ProjectId[]>([]);
  /** Each project's mark colour, picked when it joins and kept after it closes. */
  private hues = $state<Record<ProjectId, number>>({});
  /** While the last session's blocks are being read back: the list waits rather than show half of them. */
  restoring = $state(false);
  /** Each open project's mark, none the same as another's (`projectMarks`). */
  private readonly marks = $derived(projectMarks(this.list));
  private readonly store: Storage | null;
  /** The blocks of the last session, read before anything joined. */
  private readonly remembered: ProjectId[];

  constructor(store: Storage | null = storage()) {
    this.store = store;
    this.remembered = readIds(store, KEY);
    this.folded = readIds(store, FOLDED_KEY);
    const sort = store?.getItem(SORT_KEY);
    if (sort === "recent" || sort === "name") this.sort = sort;
    try {
      const value: unknown = JSON.parse(store?.getItem(HUES_KEY) ?? "{}");
      if (value && typeof value === "object") this.hues = value as Record<ProjectId, number>;
    } catch {
      // No colours kept: each project gets one again.
    }
  }

  /** The hue of `id`'s mark: its own once picked, else the first one no open project has. */
  hue(id: ProjectId): number {
    const kept = this.hues[id];
    if (typeof kept === "number") return kept;
    const taken = new Set(this.list.filter((p) => p.id !== id).map((p) => this.hues[p.id]));
    return HUES.find((h) => !taken.has(h)) ?? HUES[this.list.length % HUES.length] ?? 0;
  }

  /** Gives `id` the colour `hue` the person picked (Icon and colour…). */
  setHue(id: ProjectId, hue: number): void {
    this.hues = { ...this.hues, [id]: hue };
    this.save();
  }

  /** `project`'s two letters, which no other open project has. */
  mark(project: { id: ProjectId; name: string }): string {
    return this.marks.get(project.id) ?? projectMark(project.name);
  }

  /** Adds `project` at the end, or refreshes its entry where it is. */
  join(project: Project): void {
    const at = this.list.findIndex((p) => p.id === project.id);
    if (at < 0) this.list = [...this.list, project];
    if (typeof this.hues[project.id] !== "number") this.hues = { ...this.hues, [project.id]: this.hue(project.id) };
    else if (this.list[at] !== project) this.list = this.list.map((p, i) => (i === at ? project : p));
    this.save();
  }

  /** Takes `id` out; returns the project to show in its place (the next block, else the one before), or null. */
  close(id: ProjectId): Project | null {
    const next = this.next(id);
    if (!this.list.some((p) => p.id === id)) return next;
    this.list = this.list.filter((p) => p.id !== id);
    this.folded = this.folded.filter((f) => f !== id);
    this.save();
    return next;
  }

  /** The project to show once `id` closes: the next block, else the one before, or null. */
  next(id: ProjectId): Project | null {
    const at = this.list.findIndex((p) => p.id === id);
    if (at < 0) return this.list[0] ?? null;
    return this.list[at + 1] ?? this.list[at - 1] ?? null;
  }

  /** Moves `ids` (kept in their order) before `before`, or to the end without it. */
  moveBefore(ids: ProjectId[], before: ProjectId | null): void {
    const moving = this.list.filter((p) => ids.includes(p.id));
    const rest = this.list.filter((p) => !ids.includes(p.id));
    const at = before ? rest.findIndex((p) => p.id === before) : -1;
    this.list = at < 0 ? [...rest, ...moving] : [...rest.slice(0, at), ...moving, ...rest.slice(at)];
    this.save();
  }

  /** Orders the blocks by `sort`; `manual` brings back the order last dragged. */
  setSort(sort: ProjectSort): void {
    this.sort = sort;
    this.save();
  }

  /** Takes `ids`, the order the blocks show in, as the manual order. */
  keep(ids: ProjectId[]): void {
    const at = new Map(ids.map((id, i) => [id, i]));
    this.list = [...this.list].sort((a, b) => (at.get(a.id) ?? ids.length) - (at.get(b.id) ?? ids.length));
    this.sort = "manual";
    this.save();
  }

  isFolded(id: ProjectId): boolean {
    return this.folded.includes(id);
  }

  /** Folds or unfolds `id`'s block. */
  fold(id: ProjectId, folded = !this.isFolded(id)): void {
    this.folded = folded ? [...this.folded.filter((f) => f !== id), id] : this.folded.filter((f) => f !== id);
    this.save();
  }

  /**
   * Brings back the blocks of the last session from the core's project list,
   * before any joined since; a project the core no longer knows is left out.
   */
  async restore(transport: Transport): Promise<void> {
    const ids = this.remembered;
    if (ids.length === 0) return;
    this.restoring = true;
    let known: Project[];
    try {
      known = (await transport.call({ method: "projects.list" })).data;
    } catch {
      return;
    } finally {
      this.restoring = false;
    }
    const byId = new Map(known.map((p) => [p.id, p]));
    const back = ids.flatMap((id) => byId.get(id) ?? []);
    const joined = this.list.filter((p) => !ids.includes(p.id));
    this.list = [...back.map((p) => this.list.find((j) => j.id === p.id) ?? p), ...joined];
    for (const p of this.list)
      if (typeof this.hues[p.id] !== "number") this.hues = { ...this.hues, [p.id]: this.hue(p.id) };
    this.save();
  }

  private save(): void {
    try {
      this.store?.setItem(KEY, JSON.stringify(this.list.map((p) => p.id)));
      this.store?.setItem(FOLDED_KEY, JSON.stringify(this.folded));
      this.store?.setItem(HUES_KEY, JSON.stringify(this.hues));
      this.store?.setItem(SORT_KEY, this.sort);
    } catch {
      // A full or blocked storage only costs the blocks after a reload.
    }
  }
}

/**
 * Makes `project` the window's project, as the project menu does: what was open in the editor closes.
 * `arrive` shows what opens there (a task, a sheet) in the same step as the project: run after the
 * window had settled on the project, the list drew its Coordinator, or the row left, for a moment
 * between the two (owner, 2026-12-11). Without it the project opens on its Coordinator (ListShell).
 */
export async function showProject(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  project: ProjectId,
  arrive?: () => void,
): Promise<void> {
  const opened = (await transport.call({ method: "projects.open", params: { id: project } })).data;
  workspace.openPath = null;
  workspace.mode = "view";
  workspace.project = opened;
  arrive?.();
}

/**
 * Closes `id`'s block. The window's own project hands over to the next block
 * only once that one is open, so the list never empties in between; with no
 * other block, or when the next does not open, `leave` goes back to the start.
 */
export async function closeBlock(
  transport: Transport,
  workspace: Pick<Workspace, "project" | "openPath" | "mode">,
  id: ProjectId,
  leave: () => void,
  blocks: OpenProjects = openProjects(),
): Promise<void> {
  if (id !== workspace.project?.id) {
    blocks.close(id);
    return;
  }
  const next = blocks.next(id);
  if (!next) return leave();
  try {
    await showProject(transport, workspace, next.id);
  } catch {
    return leave();
  }
  blocks.close(id);
}

let shared: OpenProjects | null = null;

/** The window's open projects. */
export function openProjects(): OpenProjects {
  shared ??= new OpenProjects();
  return shared;
}

/** Starts over with the page's storage as it is now: tests that open projects call it after each. */
export function resetOpenProjects(): void {
  shared = null;
}

/**
 * The project's mark: two letters, from its first two words
 * ("ai-dev-process-template" is AD), else its first two letters ("shop" is SH).
 */
export function projectMark(name: string): string {
  const words = name.split(/[^\p{L}\p{N}]+/u).filter(Boolean);
  const [first = "?", second] = words;
  const letters = second ? `${[...first][0]}${[...second][0]}` : [...first].slice(0, 2).join("");
  return letters.toUpperCase();
}

/**
 * Each project's mark, different from all the others': in list order, a
 * project keeps `projectMark` unless one before it took those letters; then
 * its first letter goes with the next letter or digit of its name that makes
 * a free pair ("swishhoop_ios" after "spark-ios" is SW), and failing those
 * with a number (X2).
 */
export function projectMarks(projects: readonly { id: string; name: string }[]): Map<string, string> {
  const taken = new Set<string>();
  const marks = new Map<string, string>();
  for (const { id, name } of projects) {
    const own = projectMark(name);
    const [first = "?"] = own;
    const rest = [...name.toUpperCase()].filter((c) => /[\p{L}\p{N}]/u.test(c)).slice(1);
    const tries = [own, ...rest.map((c) => first + c), ..."23456789".split("").map((n) => first + n)];
    const mark = tries.find((t) => !taken.has(t)) ?? own;
    taken.add(mark);
    marks.set(id, mark);
  }
  return marks;
}

/** The project's name with the repository it sits in, as words: "tgym / ios". */
export function projectTitle(project: { name: string; parent?: string }): string {
  return project.parent ? `${project.parent} / ${project.name}` : project.name;
}

/** Hues far enough apart to tell up to eight projects by colour. */
export const HUES = [35, 200, 290, 145, 330, 80, 245, 5];
