// Groups of projects (ADR 0038, docs/specs/project-groups.md): open projects
// the person keeps together. The core keeps them; the list draws a group as one
// block with its projects' blocks inside, where its first open project stands.

import type { Group, GroupId, Project, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** One block of the list: a project alone, or a group with its open projects. */
export type Arranged = { kind: "project"; project: Project } | { kind: "group"; group: Group; projects: Project[] };

/**
 * The list's blocks: each group where its first open project is, with its open
 * projects in the group's order; a group with none open is left out.
 */
export function arrange(open: Project[], groups: Group[]): Arranged[] {
  const groupOf = new Map<ProjectId, Group>();
  for (const g of groups) for (const id of g.projects) groupOf.set(id, g);
  const byId = new Map(open.map((p) => [p.id, p]));
  const placed = new Set<GroupId>();
  const out: Arranged[] = [];
  for (const project of open) {
    const group = groupOf.get(project.id);
    if (!group) {
      out.push({ kind: "project", project });
      continue;
    }
    if (placed.has(group.id)) continue;
    placed.add(group.id);
    out.push({ kind: "group", group, projects: group.projects.flatMap((id) => byId.get(id) ?? []) });
  }
  return out;
}

/** The folder a path sits in, and that folder's own name; null at the top. */
export function parentOf(root: string): { path: string; name: string } | null {
  const trimmed = root.replace(/[/\\]+$/, "");
  const cut = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  if (cut <= 0) return null;
  const path = trimmed.slice(0, cut);
  const name = path.split(/[/\\]/).at(-1) ?? "";
  return name && !name.endsWith(":") ? { path, name } : null;
}

/** The list's one-line offer: open projects of one folder to group, or to add to the group their folder has. */
export type Offer = { path: string; name: string; projects: Project[]; into?: Group };

/**
 * Open projects in no group that sit in the same folder: when an open project
 * of that folder is in a group already, one or more go into that group (a new
 * group would only be a second one of the same name); else two or more make a
 * new one. The first such folder not turned down.
 */
export function offer(open: Project[], groups: Group[], declined: string[]): Offer | null {
  const groupOf = new Map<ProjectId, Group>();
  for (const g of groups) for (const id of g.projects) groupOf.set(id, g);
  const byParent = new Map<string, Offer>();
  const into = new Map<string, Group>();
  for (const p of open) {
    const parent = parentOf(p.root);
    if (!parent || declined.includes(parent.path)) continue;
    const group = groupOf.get(p.id);
    if (group) {
      if (!into.has(parent.path)) into.set(parent.path, group);
      continue;
    }
    const entry = byParent.get(parent.path) ?? { path: parent.path, name: parent.name, projects: [] };
    entry.projects.push(p);
    byParent.set(parent.path, entry);
  }
  for (const [path, entry] of byParent) {
    const group = into.get(path);
    if (group) return { ...entry, into: group };
    if (entry.projects.length > 1) return entry;
  }
  return null;
}

const DECLINED_KEY = "ovra.groups.declined";

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export class ProjectGroups {
  /** The groups as the core keeps them. */
  list = $state<Group[]>([]);
  /** Folders whose offer the person turned down. */
  declined = $state<string[]>([]);
  /** Whether the first read came back: till then the list does not know which blocks go together. */
  ready = $state(false);
  private readonly store: Storage | null;

  constructor(
    private readonly transport: Transport,
    store: Storage | null = storage(),
  ) {
    this.store = store;
    try {
      const value: unknown = JSON.parse(store?.getItem(DECLINED_KEY) ?? "[]");
      if (Array.isArray(value)) this.declined = value.filter((v): v is string => typeof v === "string");
    } catch {
      // Nothing turned down that we know of.
    }
  }

  /** Reads the groups now and again whenever the projects change; returns the stop. */
  watch(): () => void {
    void this.load();
    return this.transport.onEvent((event) => {
      if (event.type === "projects.changed") void this.load();
    });
  }

  async load(): Promise<void> {
    try {
      this.list = (await this.transport.call({ method: "projects.groups" })).data;
    } catch {
      // An older core without groups: none.
    }
    this.ready = true;
  }

  /** The group `id` is in, if any. */
  of(id: ProjectId): Group | undefined {
    return this.list.find((g) => g.projects.includes(id));
  }

  async create(name: string, projects: ProjectId[]): Promise<Group> {
    const group = (await this.transport.call({ method: "projects.group", params: { name, projects } })).data;
    await this.load();
    return group;
  }

  async rename(id: GroupId, name: string): Promise<void> {
    await this.transport.call({ method: "projects.rename_group", params: { id, name } });
    await this.load();
  }

  /** Whether agents only read project `id` (ADR 0038). */
  readOnly(id: ProjectId): boolean {
    return this.list.some((g) => g.read_only?.includes(id));
  }

  /** Sets project `id` of its group to read only, or back. */
  async setReadOnly(id: ProjectId, readOnly: boolean): Promise<void> {
    await this.transport.call({ method: "projects.set_read_only", params: { id, read_only: readOnly } });
    await this.load();
  }

  async ungroup(id: GroupId): Promise<void> {
    await this.transport.call({ method: "projects.ungroup", params: { id } });
    await this.load();
  }

  /** Into `group` before `before`, or out of any group without `group`. */
  async move(id: ProjectId, group: GroupId | null, before: ProjectId | null = null): Promise<void> {
    await this.transport.call({
      method: "projects.move",
      params: { id, ...(group ? { group } : {}), ...(before ? { before } : {}) },
    });
    await this.load();
  }

  /** Turns down the offer for the folder at `path`. */
  decline(path: string): void {
    this.declined = [...this.declined, path];
    try {
      this.store?.setItem(DECLINED_KEY, JSON.stringify(this.declined));
    } catch {
      // The offer may come back after a reload.
    }
  }
}

const shared = new WeakMap<Transport, ProjectGroups>();

/** The groups as seen through `transport`. */
export function projectGroups(transport: Transport): ProjectGroups {
  let groups = shared.get(transport);
  if (!groups) {
    groups = new ProjectGroups(transport);
    shared.set(transport, groups);
  }
  return groups;
}
