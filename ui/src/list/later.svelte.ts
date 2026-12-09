// Later (docs/specs/later.md, ADR 0039): what each project keeps to do
// later, kept current from `coordinator.later`, and which blocks show it
// unfolded (the person's choice per project, kept in the page's storage as
// "N done" is). The person, the Coordinator and task leads add items; only
// the person starts one.

import { SvelteMap } from "svelte/reactivity";
import type { CoreEvent, LaterItem, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export class Later {
  readonly #items = new SvelteMap<ProjectId, LaterItem[]>();
  readonly #asked = new Set<ProjectId>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  /** `project`'s items in the person's order; loads them the first time. */
  items(project: ProjectId): LaterItem[] {
    if (!this.#asked.has(project)) {
      this.#asked.add(project);
      void this.load(project).catch(() => this.#asked.delete(project));
    }
    return this.#items.get(project) ?? [];
  }

  async load(project: ProjectId): Promise<void> {
    const { data } = await this.transport.call({ method: "coordinator.later", params: { project } });
    this.#items.set(project, data.items);
  }

  /** Keeps `text` for later: its first line is the title, the rest the note. */
  async keep(project: ProjectId, text: string): Promise<void> {
    const { title, note } = split(text);
    await this.transport.call({
      method: "coordinator.later_add",
      params: { project, title, ...(note ? { note } : {}) },
    });
  }

  async start(project: ProjectId, id: number): Promise<void> {
    this.#set(
      project,
      this.#of(project).filter((i) => i.id !== id),
    );
    try {
      await this.transport.call({ method: "coordinator.later_start", params: { project, id } });
    } catch (err) {
      await this.load(project).catch(() => {});
      throw err;
    }
  }

  async rename(project: ProjectId, item: LaterItem, title: string): Promise<void> {
    await this.transport.call({
      method: "coordinator.later_edit",
      params: { project, id: item.id, title, ...(item.note ? { note: item.note } : {}) },
    });
  }

  /** Drops `id` at once; `undrop` is its Undo. */
  async drop(project: ProjectId, id: number): Promise<void> {
    this.#set(
      project,
      this.#of(project).filter((i) => i.id !== id),
    );
    await this.transport.call({ method: "coordinator.later_drop", params: { project, id } });
  }

  async undrop(project: ProjectId, id: number): Promise<void> {
    await this.transport.call({ method: "coordinator.later_undrop", params: { project, id } });
  }

  /** Moves `id` before `before`, or last. */
  async move(project: ProjectId, id: number, before: number | null): Promise<void> {
    await this.transport.call({
      method: "coordinator.later_move",
      params: { project, id, ...(before === null ? {} : { before }) },
    });
  }

  #of(project: ProjectId): LaterItem[] {
    return this.#items.get(project) ?? [];
  }

  #set(project: ProjectId, items: LaterItem[]): void {
    this.#items.set(project, items);
  }

  private apply(event: CoreEvent): void {
    if (event.type === "coordinator.later") this.#items.set(event.data.project, event.data.items);
  }
}

/** A text's first line as the title, the rest as the note. */
export function split(text: string): { title: string; note: string } {
  const lines = text.trim().split("\n");
  return { title: (lines[0] ?? "").trim(), note: lines.slice(1).join("\n").trim() };
}

/** Where an item came from, in grey after its title; nothing for the person's own (the default). */
export function fromWords(item: LaterItem): string {
  switch (item.from.kind) {
    case "you":
      return "";
    case "coordinator":
      return "Coordinator";
    case "task":
      return item.from.title;
  }
}

const instances = new WeakMap<Transport, Later>();

/** The Later items of `transport`'s projects. */
export function later(transport: Transport): Later {
  let found = instances.get(transport);
  if (!found) {
    found = new Later(transport);
    instances.set(transport, found);
  }
  return found;
}

const KEY = "ovra.list.later_open";

function read(): ProjectId[] {
  try {
    const value: unknown = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(value) ? value.filter((id): id is ProjectId => typeof id === "string") : [];
  } catch {
    return [];
  }
}

/** Which blocks show their Later items: folded unless the person opened it. */
class LaterFold {
  private open = $state<ProjectId[]>(read());

  /** Tests: every block folded again, as storage is cleared. */
  reset(): void {
    this.open = [];
  }

  isOpen(project: ProjectId): boolean {
    return this.open.includes(project);
  }

  toggle(project: ProjectId): void {
    this.open = this.isOpen(project) ? this.open.filter((id) => id !== project) : [...this.open, project];
    try {
      localStorage.setItem(KEY, JSON.stringify(this.open));
    } catch {
      // No storage: the choice lasts this page.
    }
  }
}

export const laterFold = new LaterFold();
