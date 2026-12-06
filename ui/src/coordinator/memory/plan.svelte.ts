// The project's plan (ADR 0034): kept current from `coordinator.plan`, read
// by the setup page's "Keep a plan" and, later, the Plan page.

import { SvelteMap } from "svelte/reactivity";
import type { CoreEvent, Plan, ProjectId } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";

export class CoordinatorPlans {
  readonly #plans = new SvelteMap<ProjectId, Plan>();
  readonly #watched = new Set<ProjectId>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  /** `project`'s plan; null until loaded. */
  plan(project: ProjectId): Plan | null {
    return this.#plans.get(project) ?? null;
  }

  /** Loads `project`'s plan once; events keep it current. */
  watch(project: ProjectId): void {
    if (this.#watched.has(project)) return;
    this.#watched.add(project);
    this.load(project).catch(() => this.#watched.delete(project));
  }

  async load(project: ProjectId): Promise<void> {
    const { data } = await this.transport.call({ method: "coordinator.plan", params: { project } });
    this.#plans.set(project, data);
  }

  /** "Keep a plan": shown at once, put back if the core refuses. */
  async setOn(project: ProjectId, on: boolean): Promise<void> {
    const before = this.plan(project);
    this.#plans.set(project, { ...(before ?? {}), on });
    try {
      await this.transport.call({ method: "coordinator.set_plan", params: { project, on } });
    } catch (err) {
      this.#plans.set(project, before ?? { on: !on });
      throw err;
    }
  }

  private apply(event: CoreEvent): void {
    if (event.type === "coordinator.plan") this.#plans.set(event.data.project, event.data.plan);
  }
}

const instances = new WeakMap<Transport, CoordinatorPlans>();

/** The plans of `transport`'s projects. */
export function coordinatorPlans(transport: Transport): CoordinatorPlans {
  let found = instances.get(transport);
  if (!found) {
    found = new CoordinatorPlans(transport);
    instances.set(transport, found);
  }
  return found;
}
