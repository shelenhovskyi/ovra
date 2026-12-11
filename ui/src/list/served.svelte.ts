// Tasks an agent started in another project for a task of this window
// (`start_task`, docs/specs/tasks-in-other-projects.md) are drawn under that
// task, whether or not their own project is a block of the window: an agent
// may open a folder the person never opened, and the person must still see
// and open what it started. Sessions are read per project, so a project that
// is no block is read here once it holds such a task; its events keep it
// current after that. Every project's name is kept for the rows' labels.

import { type AgentSessions, agentSessions } from "../agents/sessions.svelte";
import type { Project, ProjectId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

export class ServedElsewhere {
  /** Every project the core lists, by id: its name. */
  names = $state<Record<ProjectId, string>>({});

  constructor(
    private readonly transport: Transport,
    private readonly sessions: AgentSessions = agentSessions(transport),
  ) {}

  /** Reads now, again when the projects change, and a project whose tasks change; returns the stop. */
  watch(): () => void {
    void this.readAll();
    return this.transport.onEvent((event) => {
      if (event.type === "projects.changed") void this.readAll();
      else if (event.type === "orchestration.changed") void this.read(event.data.project);
    });
  }

  /** `id`'s name, or "" while it is not known. */
  name(id: ProjectId): string {
    return this.names[id] ?? "";
  }

  /**
   * The projects outside `open` that run a task for a task of one in `open`: their cards are drawn too, each
   * under the task it serves (`underServed`).
   */
  outside(open: ReadonlySet<ProjectId>): ProjectId[] {
    const found = new Set<ProjectId>();
    for (const [id, role] of this.sessions.roles) {
      if (role.kind !== "worker" || !role.serves || !open.has(role.serves.project)) continue;
      const project = this.sessions.byId.get(id)?.project;
      if (project !== undefined && !open.has(project)) found.add(project);
    }
    return [...found];
  }

  private async readAll(): Promise<void> {
    let projects: Project[];
    try {
      projects = (await this.transport.call({ method: "projects.list" })).data;
    } catch {
      return;
    }
    this.names = Object.fromEntries(projects.map((p) => [p.id, p.name]));
    await Promise.all(projects.map((p) => this.read(p.id)));
  }

  /** Reads `project`'s sessions when it is not read yet and one of its tasks serves another project's. */
  private async read(project: ProjectId): Promise<void> {
    if (this.sessions.knows(project)) return;
    try {
      const { data } = await this.transport.call({ method: "orchestration.list", params: { project } });
      if (data.some((task) => task.serves && task.serves.project !== project)) await this.sessions.show(project);
    } catch {
      // A project that is gone, or a core without tasks: nothing serves from there.
    }
  }
}

const instances = new WeakMap<Transport, ServedElsewhere>();

/** The one watcher per connection; it starts watching when first asked for. */
export function servedElsewhere(transport: Transport): ServedElsewhere {
  let served = instances.get(transport);
  if (!served) {
    served = new ServedElsewhere(transport);
    served.watch();
    instances.set(transport, served);
  }
  return served;
}

/** Every project's name by id, for a row or line that names another project. */
export function projectNames(transport: Transport): Pick<ServedElsewhere, "name"> {
  return servedElsewhere(transport);
}
