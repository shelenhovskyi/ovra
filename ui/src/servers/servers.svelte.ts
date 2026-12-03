// The open project's servers for one work dir (the main checkout or a
// worker's worktree): definitions from `.ovra/servers.json` and the servers
// that ran, kept current from `servers.status`. Or, `everywhere`, the
// servers that ran in every work dir of the project, without definitions.

import type {
  CoreEvent,
  ProjectId,
  ServerDef,
  DevServerId as ServerId,
  DevServerInfo as ServerInfo,
  ServerList,
  ServerStatus,
  SessionId,
} from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";

export class ProjectServers {
  project = $state<ProjectId | null>(null);
  workDir = $state<SessionId | null>(null);
  everywhere = $state(false);
  list = $state<ServerList | null>(null);
  /** Why servers cannot run here at all (no Linux sandbox). */
  unavailable = $state<string | null>(null);
  /** The last call that failed. */
  error = $state<string | null>(null);
  /**
   * A start without a sandbox that waits for the person: the definition, from `.ovra/servers.json` (which agents
   * can write), runs on this computer as them, so a new or changed one is shown once before it runs.
   */
  confirming = $state<{
    definition: ServerDef;
    project: ProjectId;
    workDir: SessionId | null;
    restart: ServerId | null;
  } | null>(null);
  /** Servers seen stopping, on a person's or an agent's request. */
  private stopped = $state<ServerId[]>([]);
  private latest = 0;
  private readonly off: () => void;

  constructor(private readonly transport: Transport) {
    this.off = transport.onEvent((event) => this.apply(event));
  }

  dispose(): void {
    this.off();
  }

  async show(project: ProjectId | null, workDir: SessionId | null, everywhere = false): Promise<void> {
    if (project !== this.project || workDir !== this.workDir || everywhere !== this.everywhere) {
      this.list = null;
      this.confirming = null;
    }
    this.project = project;
    this.workDir = workDir;
    this.everywhere = everywhere;
    await this.reload();
  }

  async reload(): Promise<void> {
    const project = this.project;
    const mine = ++this.latest;
    if (!project) return;
    try {
      const data = this.everywhere
        ? {
            definitions: [],
            servers: (await this.transport.call({ method: "servers.overview", params: { project } })).data.servers,
            error: null,
          }
        : (await this.transport.call({ method: "servers.list", params: { project, work_dir: this.workDir } })).data;
      if (mine !== this.latest) return;
      this.list = data;
      this.unavailable = null;
      this.error = null;
    } catch (err) {
      if (mine !== this.latest) return;
      if (err instanceof CoreError && err.code === "unavailable") this.unavailable = err.error.message;
      else this.error = message(err);
    }
  }

  /** Starts definition `name`; answers the new server, or null when the call failed. */
  async start(name: string): Promise<ServerInfo | null> {
    const project = this.project;
    if (!project) return null;
    return this.act(null, () =>
      this.transport.call({ method: "servers.start", params: { project, name, work_dir: this.workDir } }),
    );
  }

  /** Runs the definition the person saw (`confirming`), in the place it was asked for. */
  async confirm(): Promise<ServerInfo | null> {
    const waiting = this.confirming;
    this.confirming = null;
    if (!waiting) return null;
    const { definition: confirm, project, workDir } = waiting;
    return waiting.restart
      ? this.restart(waiting.restart, confirm)
      : this.act(null, () =>
          this.transport.call({
            method: "servers.start",
            params: { project, name: confirm.name, work_dir: workDir, confirm },
          }),
        );
  }

  async stop(id: ServerId): Promise<ServerInfo | null> {
    return this.act(null, async () => {
      await this.transport.call({ method: "servers.stop", params: { id } });
      if (!this.stopped.includes(id)) this.stopped = [...this.stopped, id];
      return null;
    });
  }

  async restart(id: ServerId, confirm?: ServerDef): Promise<ServerInfo | null> {
    return this.act(id, () => this.transport.call({ method: "servers.restart", params: { id, confirm } }));
  }

  /** The server's status in words; one that was asked to stop did not fail, whatever its exit code. */
  statusOf(server: ServerInfo): string {
    return statusText(server.status, this.stopped.includes(server.id));
  }

  /** Whether the server ended with an error on its own: its output says why. */
  failed(server: ServerInfo): boolean {
    return failedStart(server.status, this.stopped.includes(server.id));
  }

  /** The newest server started from definition `name`, if any. */
  latestOf(name: string): ServerInfo | undefined {
    return this.list?.servers.filter((s) => s.name === name).at(-1);
  }

  private async act(
    restart: ServerId | null,
    call: () => Promise<
      { type: "servers.server"; data: ServerInfo } | { type: "servers.confirm"; data: { definition: ServerDef } } | null
    >,
  ): Promise<ServerInfo | null> {
    const { project, workDir } = this;
    try {
      const reply = await call();
      this.error = null;
      if (reply?.type === "servers.confirm") {
        // Asked for one place: shown only while the panel still shows it.
        if (project && project === this.project && workDir === this.workDir)
          this.confirming = { definition: reply.data.definition, project, workDir, restart };
        return null;
      }
      if (reply) this.upsert(reply.data);
      return reply?.data ?? null;
    } catch (err) {
      if (err instanceof CoreError && err.code === "unavailable") this.unavailable = err.error.message;
      else this.error = message(err);
      return null;
    }
  }

  private upsert(info: ServerInfo): void {
    if (info.status.state === "stopping" && !this.stopped.includes(info.id)) this.stopped = [...this.stopped, info.id];
    // A restart is a new run: how the last one ended no longer says anything.
    if (info.status.state === "starting" && this.stopped.includes(info.id))
      this.stopped = this.stopped.filter((id) => id !== info.id);
    if (!this.list || info.project !== this.project) return;
    const others = this.list.servers.filter((s) => s.id !== info.id);
    this.list = { ...this.list, servers: [...others, info] };
  }

  private apply(event: CoreEvent): void {
    if (event.type === "info.resync") {
      void this.reload();
      return;
    }
    if (event.type !== "servers.status" || event.data.project !== this.project || !this.list) return;
    const { id, status, generation } = event.data;
    const known = this.list.servers.find((s) => s.id === id);
    if (known) this.upsert({ ...known, status, generation });
    // A server someone else started (an agent, another window).
    else if (status.state === "starting") void this.reload();
  }
}

/**
 * `ready`, `stopped: the command failed`, `failed: port 5173 is taken`; the
 * exit code is `exitDetail`'s. A server that was `stopped` on request ends
 * with whatever code its signal gave: that is no failure.
 */
export function statusText(status: ServerStatus, stopped = false): string {
  switch (status.state) {
    case "exited":
      if (status.code === null || stopped) return "stopped";
      return status.code === 0 ? "exited" : "stopped: the command failed";
    case "failed":
      return `failed: ${status.reason}`;
    default:
      return status.state;
  }
}

/** The exit code, for a tooltip: who needs it can find it, it does not lead. */
export function exitDetail(status: ServerStatus): string | undefined {
  if (status.state !== "exited") return undefined;
  return status.code === null ? "Ended by a signal" : `Exit code ${status.code}`;
}

/** Whether the server ended on its own with an error: its output says why. */
export function failedStart(status: ServerStatus, stopped = false): boolean {
  if (status.state === "failed") return true;
  return status.state === "exited" && !stopped && status.code !== null && status.code !== 0;
}

export function running(status: ServerStatus): boolean {
  return status.state === "starting" || status.state === "ready" || status.state === "stopping";
}

export function message(err: unknown): string {
  if (err instanceof CoreError) return err.error.message;
  if (err instanceof Error) return err.message;
  return String(err);
}
