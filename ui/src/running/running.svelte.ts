// What runs now, everywhere this window knows of (the top bar's "N
// running"): tasks whose agents work, dev servers, commands in terminals,
// agent browsers with pages open, and the next scheduled run. One per
// transport. Tasks come from the projects this window has shown; servers,
// terminals, browsers and schedules from every project.

import { SvelteMap } from "svelte/reactivity";
import { type AgentSessions, agentSessions } from "../agents/sessions.svelte";
import { isBusy } from "../agents/status";
import { approvalQueue } from "../approvals/queue.svelte";
import { taskBoards } from "../board/boards.svelte";
import { sessionBrowsers } from "../browser/browser.svelte";
import { type Card, cards, factsOf } from "../home/cards";
import { inBackground } from "../kit/status";
import { unowned } from "../kit/unowned.svelte";
import type {
  CommandNow,
  CoreEvent,
  DevServerId,
  DevServerInfo,
  PageInfo,
  ProjectId,
  Schedule,
  SessionId,
  TerminalId,
} from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { liveNeeds } from "../needs/live.svelte";
import { schedules } from "../schedules/schedules.svelte";
import { running as serverRuns } from "../servers/servers.svelte";

export type RunningBrowser = { session: SessionId; title: string; pages: PageInfo[] };

export class RunningNow {
  readonly #transport: Transport;
  readonly #sessions: AgentSessions;
  /** Every project's dev servers that ran, as `servers.overview` and `servers.status` told. */
  readonly #servers = new SvelteMap<DevServerId, DevServerInfo>();
  /** The command each terminal's shell runs now. */
  readonly commandsById = new SvelteMap<TerminalId, CommandNow>();
  /** Each project's name, for rows of another project than the open one. */
  names = $state<Record<ProjectId, string>>({});

  /** Tasks whose agents work now, of every project this window has shown. */
  readonly tasks: Card[] = $derived.by(() => {
    const sessions = this.#sessions;
    // Only projects where an agent is busy: the cards of the rest are not read at all.
    const projects = new Set(
      [...sessions.byId.values()].filter((s) => isBusy(s.status) || inBackground(s)).map((s) => s.project),
    );
    const approvals = approvalQueue(this.#transport);
    const boards = taskBoards(this.#transport);
    const list = liveNeeds(this.#transport).list;
    return [...projects].flatMap((project) =>
      cards(factsOf(sessions, approvals, boards, project, list)).filter(
        (card) => card.word === "working" || card.word === "background",
      ),
    );
  });

  readonly servers: DevServerInfo[] = $derived(
    [...this.#servers.values()].filter((s) => serverRuns(s.status)).sort((a, b) => a.port - b.port),
  );

  readonly commands: ({ id: TerminalId } & CommandNow)[] = $derived(
    [...this.commandsById].map(([id, now]) => ({ id, ...now })).sort((a, b) => a.since_ms - b.since_ms),
  );

  readonly browsers: RunningBrowser[] = $derived.by(() => {
    const sessions = this.#sessions;
    return [...sessionBrowsers(this.#transport).pages]
      .filter(([, pages]) => pages.length > 0)
      .map(([session, pages]) => ({ session, title: sessions.byId.get(session)?.title || "Task", pages }));
  });

  /** The next scheduled run of any project, while schedules are on. */
  readonly next: Schedule | null = $derived.by(() => {
    const all = schedules(this.#transport);
    if (!all.on) return null;
    let next: Schedule | null = null;
    for (const list of Object.values(all.byProject))
      for (const s of list) if (s.next_ms !== null && (!next || s.next_ms < (next.next_ms ?? 0))) next = s;
    return next;
  });

  /** How many things run; the next scheduled run is not one of them. */
  readonly count = $derived(this.tasks.length + this.servers.length + this.commands.length + this.browsers.length);

  constructor(transport: Transport) {
    this.#transport = transport;
    this.#sessions = agentSessions(transport);
    transport.onEvent((event) => this.apply(event));
    // Schedules switched on: every project's next run counts.
    $effect.root(() => {
      $effect(() => {
        if (schedules(transport).on) void this.loadSchedules();
      });
    });
    void Promise.resolve().then(() => this.load());
  }

  /** Stops the command in terminal `id` as Ctrl+C would; the shell stays. */
  async interrupt(id: TerminalId): Promise<void> {
    await this.#transport.call({ method: "terminals.input", params: { id, data: "\x03" } });
  }

  async stopServer(id: DevServerId): Promise<void> {
    await this.#transport.call({ method: "servers.stop", params: { id } });
  }

  async stopTask(session: SessionId): Promise<void> {
    await this.#sessions.stop(session);
  }

  /**
   * "Stop all": stops every task that works and every command its terminals
   * run, as each row's Stop does. The tasks it stopped, for Undo; rejects
   * when one did not stop.
   */
  async stopAll(): Promise<SessionId[]> {
    const tasks = this.tasks.map((card) => card.id);
    const results = await Promise.allSettled([
      ...tasks.map((id) => this.stopTask(id)),
      ...this.commands.map((command) => this.interrupt(command.id)),
    ]);
    const failed = results.filter((r) => r.status === "rejected").length;
    if (failed > 0) throw new Error(failed === 1 ? "One did not stop." : `${failed} did not stop.`);
    return tasks;
  }

  /** Undo of "Stop all": the stopped tasks go on where they were, each at its own level; how many could not. */
  async goOn(tasks: SessionId[]): Promise<number> {
    const { data } = await this.#transport.call({ method: "agents.go_on", params: { sessions: tasks } });
    return data.left.length;
  }

  /** Closes every page of the session's browser. */
  async closeBrowser(session: SessionId): Promise<void> {
    const browsers = sessionBrowsers(this.#transport);
    await Promise.all(browsers.of(session).map((page) => browsers.close(page)));
  }

  private async load(): Promise<void> {
    await Promise.all([this.loadCommands(), this.loadProjects()]);
  }

  private async loadCommands(): Promise<void> {
    try {
      const { data } = await this.#transport.call({ method: "terminals.commands" });
      this.commandsById.clear();
      for (const { id, line, since_ms } of data.commands) this.commandsById.set(id, { line, since_ms });
    } catch {
      // A core without terminals runs no commands.
    }
  }

  private async projects(): Promise<ProjectId[]> {
    try {
      const { data } = await this.#transport.call({ method: "projects.list" });
      this.names = Object.fromEntries(data.map((p) => [p.id, p.name]));
      return data.map((p) => p.id);
    } catch {
      return [];
    }
  }

  private async loadProjects(): Promise<void> {
    const projects = await this.projects();
    await Promise.all(projects.map((project) => this.loadServers(project)));
    if (schedules(this.#transport).on) await this.loadSchedules(projects);
  }

  private async loadServers(project: ProjectId): Promise<void> {
    try {
      const { data } = await this.#transport.call({ method: "servers.overview", params: { project } });
      for (const [id, server] of this.#servers) if (server.project === project) this.#servers.delete(id);
      for (const server of data.servers) this.#servers.set(server.id, server);
    } catch {
      // Servers cannot run here (no sandbox), or the project went away.
    }
  }

  private async loadSchedules(given?: ProjectId[]): Promise<void> {
    const projects = given ?? (await this.projects());
    const all = schedules(this.#transport);
    await Promise.all(projects.map((project) => all.load(project).catch(() => {})));
  }

  private apply(event: CoreEvent): void {
    if (event.type === "info.resync") void this.load();
    else if (event.type === "terminals.command") {
      const { id, command } = event.data;
      if (command) this.commandsById.set(id, command);
      else this.commandsById.delete(id);
    } else if (event.type === "terminals.exited") this.commandsById.delete(event.data.id);
    else if (event.type === "servers.status") {
      const { id, project, status, generation } = event.data;
      const known = this.#servers.get(id);
      if (known) this.#servers.set(id, { ...known, status, generation });
      // A server someone started (an agent, another window).
      else if (status.state === "starting") void this.loadServers(project);
    }
  }
}

const instances = new WeakMap<Transport, RunningNow>();

export function runningNow(transport: Transport): RunningNow {
  let found = instances.get(transport);
  if (!found) {
    found = unowned(() => new RunningNow(transport));
    instances.set(transport, found);
  }
  return found;
}
