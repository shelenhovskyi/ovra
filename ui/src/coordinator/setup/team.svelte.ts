// How each project's Coordinator works (`team.*`, ADR 0033,
// docs/specs/coordinator-setup.md): its agent templates, who does what, pace
// and the computer's share, loaded when the setup page asks and kept current
// from `team.changed`. One per transport.

import { SvelteMap } from "svelte/reactivity";
import type { Computer, More, Pace, Place, ProjectId, Setup, Steps, Template } from "../../lib/protocol";
import type { Transport } from "../../lib/transport";

/** "Agents at once" at each computer level (spec section 5). */
const AGENTS_AT: Record<Computer, number> = {
  light: 2,
  balanced: 3,
  most: 6,
};

/** The person's own "Agents at once" when it is not the level's: the page then says Custom. */
export function custom(setup: Pick<Setup, "computer" | "agents_at_once">): number | null {
  const at = setup.agents_at_once;
  return at !== undefined && at !== AGENTS_AT[setup.computer] ? at : null;
}

export class Team {
  #setups = new SvelteMap<ProjectId, Setup>();
  #asked = new Set<ProjectId>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => {
      if (event.type !== "team.changed") return;
      const { project } = event.data;
      for (const id of [...this.#asked]) if (!project || project === id) void this.load(id);
    });
  }

  /** `project`'s setup once loaded; asks for it the first time. */
  setup(project: ProjectId): Setup | null {
    if (!this.#asked.has(project)) {
      this.#asked.add(project);
      void this.load(project);
    }
    return this.#setups.get(project) ?? null;
  }

  async load(project: ProjectId): Promise<void> {
    try {
      const { data } = await this.transport.call({
        method: "team.get",
        params: { project },
      });
      this.#setups.set(project, data);
    } catch {
      // A core without the setup: the page shows nothing to change.
    }
  }

  /** Shows `patch` at once and sends it; the core's answer (or a reload after a refusal) settles it. */
  async #change(project: ProjectId, patch: Partial<Setup>, send: () => Promise<unknown>): Promise<void> {
    const before = this.#setups.get(project);
    if (before) this.#setups.set(project, { ...before, ...patch });
    try {
      await send();
    } finally {
      await this.load(project);
    }
  }

  setPace(project: ProjectId, pace: Pace): Promise<void> {
    return this.#change(project, { pace }, () =>
      this.transport.call({
        method: "team.set_pace",
        params: { project, pace },
      }),
    );
  }

  setComputer(project: ProjectId, computer: Computer): Promise<void> {
    return this.#change(project, { computer }, () =>
      this.transport.call({
        method: "team.set_computer",
        params: { computer },
      }),
    );
  }

  /** Refused (and kept off) unless the project's origin is on github.com. */
  setCloud(project: ProjectId, on: boolean): Promise<void> {
    return this.#change(project, { cloud: on }, () =>
      this.transport.call({
        method: "team.set_cloud",
        params: { project, on },
      }),
    );
  }

  /** Changes `project`'s More settings by `patch`; a field set to undefined goes back to its default. */
  setMore(project: ProjectId, patch: Partial<More>): Promise<void> {
    const more = { ...(this.#setups.get(project)?.more ?? {}), ...patch };
    return this.#change(project, { more }, () =>
      this.transport.call({
        method: "team.set_more",
        params: { project, more },
      }),
    );
  }

  setSteps(project: ProjectId, steps: Steps): Promise<void> {
    return this.#change(project, { steps }, () =>
      this.transport.call({
        method: "team.set_steps",
        params: { project, steps },
      }),
    );
  }

  async saveTemplate(project: ProjectId, place: Place, template: Template): Promise<void> {
    await this.transport.call({
      method: "team.save_template",
      params: { project, place, template },
    });
    await this.load(project);
  }

  async removeTemplate(project: ProjectId, place: Place, name: string): Promise<void> {
    await this.transport.call({
      method: "team.remove_template",
      params: { project, place, name },
    });
    await this.load(project);
  }
}

const instances = new WeakMap<Transport, Team>();

/** The setups of `transport`'s projects. */
export function team(transport: Transport): Team {
  let found = instances.get(transport);
  if (!found) {
    found = new Team(transport);
    instances.set(transport, found);
  }
  return found;
}

/** Whether the setup page is open in place of the Coordinator's conversation. */
class SetupPlace {
  open = $state(false);
}

export const setupPage = new SetupPlace();
