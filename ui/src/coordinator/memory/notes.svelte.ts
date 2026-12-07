// What the Coordinator remembers (ADR 0034, docs/specs/plan-and-memory.md):
// each project's notes, kept current from `coordinator.notes`. The person
// edits, forgets (with Undo) or makes a note a rule in AGENTS.md; the
// Coordinator alone writes new ones.

import { SvelteMap } from "svelte/reactivity";
import { rememberRule } from "../../catalog/teach";
import type { CoreEvent, Note, ProjectId } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";

export class CoordinatorNotes {
  readonly #notes = new SvelteMap<ProjectId, Note[]>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  /** `project`'s notes, newest first; empty until loaded. */
  notes(project: ProjectId): Note[] {
    return this.#notes.get(project) ?? [];
  }

  /** Whether `project`'s notes have come from the core yet. */
  loaded(project: ProjectId): boolean {
    return this.#notes.has(project);
  }

  async load(project: ProjectId): Promise<void> {
    const { data } = await this.transport.call({ method: "coordinator.notes", params: { project } });
    this.#notes.set(project, data.notes);
  }

  /** The person's own words for `note`. */
  async edit(project: ProjectId, id: number, text: string): Promise<void> {
    await this.transport.call({ method: "coordinator.note_edit", params: { project, id, text } });
  }

  /** Forgets `note` at once: gone here before the core answers. */
  async forget(project: ProjectId, note: Note): Promise<void> {
    this.#notes.set(
      project,
      this.notes(project).filter((n) => n.id !== note.id),
    );
    try {
      await this.transport.call({ method: "coordinator.forget", params: { project, id: note.id } });
    } catch (err) {
      await this.load(project).catch(() => {});
      throw err;
    }
  }

  /** Keeps the lesson the Coordinator proposed on conversation line `line`. */
  async keepLesson(project: ProjectId, line: number): Promise<void> {
    await this.transport.call({ method: "coordinator.keep_lesson", params: { project, line } });
  }

  /** Undo of a forget. */
  async unforget(project: ProjectId, note: Note): Promise<void> {
    await this.transport.call({ method: "coordinator.unforget", params: { project, note } });
  }

  /** Adds the note's words under Rules in AGENTS.md, then forgets it: a rule says it from then on. */
  async makeRule(project: ProjectId, note: Note): Promise<void> {
    await rememberRule(this.transport, project, note.text);
    await this.forget(project, note);
  }

  private apply(event: CoreEvent): void {
    if (event.type === "coordinator.notes") this.#notes.set(event.data.project, event.data.notes);
  }
}

const instances = new WeakMap<Transport, CoordinatorNotes>();

/** The notes of `transport`'s projects. */
export function coordinatorNotes(transport: Transport): CoordinatorNotes {
  let found = instances.get(transport);
  if (!found) {
    found = new CoordinatorNotes(transport);
    instances.set(transport, found);
  }
  return found;
}

/** Whether the Plan and memory page is open in place of the Coordinator's conversation, and which half shows. */
class MemoryPlace {
  open = $state(false);
  /** With a plan, the page opens on it; Memory is the other half. */
  view = $state<"plan" | "memory">("plan");

  show(view: "plan" | "memory"): void {
    this.view = view;
    this.open = true;
  }
}

export const memoryPage = new MemoryPlace();
