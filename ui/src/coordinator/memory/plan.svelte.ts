// The project's plan (ADR 0034): kept current from `coordinator.plan`, read
// by the setup page's "Keep a plan" and, later, the Plan page.

import { SvelteMap, SvelteSet } from "svelte/reactivity";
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

  /**
   * Whether the Coordinator should still offer to keep a plan in `project`:
   * only until the person answered the offer or set "Keep a plan" either
   * way (kept in this browser, as unread marks are).
   */
  mayOffer(project: ProjectId): boolean {
    return !this.plan(project)?.on && !this.#settled.has(project) && !settledHere(project);
  }

  /** The offer was answered: it is not made again in `project`. */
  settle(project: ProjectId): void {
    this.#settled.add(project);
    try {
      localStorage.setItem(SETTLED + project, "1");
    } catch {
      // No storage: it is not offered again until the window reloads.
    }
  }

  readonly #settled = new SvelteSet<ProjectId>();
  readonly #drafting = new SvelteMap<ProjectId, Drafting>();

  /** Where the Coordinator is with writing `project`'s plan the person asked for; null when not asked or written. */
  drafting(project: ProjectId): Drafting | null {
    return this.#drafting.get(project) ?? null;
  }

  /**
   * "Keep a plan" from the offer: on, then the Coordinator writes the plan of
   * the work it started. Turning it on alone leaves the plan empty: nothing
   * asks the Coordinator to answer until the person writes again.
   */
  async keep(project: ProjectId, tell: (text: string) => Promise<void>): Promise<void> {
    await this.setOn(project, true);
    // Before it is told: its answer's events may come before the call returns.
    this.#drafting.set(project, "asked");
    try {
      await tell(KEEP_PLAN);
    } catch (err) {
      this.#drafting.delete(project);
      throw err;
    }
  }

  /** "Keep a plan": shown at once, put back if the core refuses. */
  async setOn(project: ProjectId, on: boolean): Promise<void> {
    this.settle(project);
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
    if (event.type === "coordinator.message") {
      const { project, entry, answering = [] } = event.data;
      const was = this.#drafting.get(project);
      // The person wrote again: what it answered is behind them.
      if (was === "answered" && entry?.kind === "you") this.#drafting.delete(project);
      else if (was === "asked" && answering.length > 0) this.#drafting.set(project, "answering");
      else if (was === "answering" && answering.length === 0) this.#drafting.set(project, "answered");
      return;
    }
    if (event.type !== "coordinator.plan") return;
    const { project, plan } = event.data;
    this.#plans.set(project, plan);
    if (plan.goal || (plan.stops?.length ?? 0) > 0 || !plan.on) this.#drafting.delete(project);
  }
}

/** What "Plan it together" tells the Coordinator: the person's one press instead of a prompt to write. */
export const DRAFT_PLAN = "Let's plan this project: the goal, what done means and the stops on the way.";

/** Asked to write the plan; answering that; answered without writing it (it asked back, say). */
export type Drafting = "asked" | "answering" | "answered";

/** What "Keep a plan" on the offer tells the Coordinator: write the plan of what it started. */
export const KEEP_PLAN =
  "Keep a plan of the work you started: the goal, what done means and the stops on the way, with the tasks already started.";

/** Where this browser keeps that the plan offer was answered, by project. */
const SETTLED = "ovra.plan-offer-settled.";

function settledHere(project: ProjectId): boolean {
  try {
    return localStorage.getItem(SETTLED + project) !== null;
  } catch {
    return false;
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
