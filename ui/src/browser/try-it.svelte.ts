// "Try it" on a task's result (docs/specs/task-view.md): runs the project's
// dev servers in the copy the agent worked in and shows the first one in that
// agent's browser, so the person sees the result before they keep it. It does
// only what the person can already do by hand in Servers and the browser
// pane: the servers run in their sandbox pod (or, without a sandbox on
// macOS, as the person's own start would), the page in the session's
// sandboxed browser behind its netproxy. Nothing new is reachable.

import type {
  CoreEvent,
  ProjectId,
  ServerDef,
  DevServerId as ServerId,
  DevServerInfo as ServerInfo,
  ServerStatus,
  SessionId,
} from "../lib/protocol";
import { CoreError, type Transport } from "../lib/transport";
import { type SessionBrowsers, sessionBrowsers } from "./browser.svelte";

export type TryState = { kind: "idle" } | { kind: "starting"; name: string } | { kind: "failed"; message: string };

export class TryIt {
  /** The servers defined for the work dir, in the file's order; the first is the one shown. */
  definitions = $state<ServerDef[]>([]);
  /** Whether both servers and the session's browser can run here. */
  available = $state(false);
  state = $state<TryState>({ kind: "idle" });
  private servers: ServerInfo[] = [];
  /** Statuses seen since a run began, by server: an event may come before `servers.start` answers. */
  private seen = new Map<ServerId, ServerStatus>();
  private waiting: { id: ServerId; done: (status: ServerStatus) => void } | null = null;
  private readonly browsers: SessionBrowsers;
  private readonly off: () => void;

  constructor(
    private readonly transport: Transport,
    readonly project: ProjectId,
    readonly session: SessionId,
  ) {
    this.browsers = sessionBrowsers(transport);
    this.off = transport.onEvent((event) => this.apply(event));
  }

  dispose(): void {
    this.off();
    this.waiting = null;
  }

  /** Reads the work dir's servers and whether the session's browser runs; quietly unavailable on any error. */
  async load(): Promise<void> {
    const { project, session } = this;
    try {
      const [list, browser] = await Promise.all([
        this.transport.call({ method: "servers.list", params: { project, work_dir: session } }),
        this.transport.call({ method: "browser.status", params: { session } }),
      ]);
      this.definitions = list.data.definitions;
      this.servers = list.data.servers;
      this.available = this.definitions.length > 0 && browser.data.state === "available";
    } catch {
      this.available = false;
    }
  }

  /** Starts the servers that do not run, waits for the first to be ready, and shows it in the session's browser. */
  async run(): Promise<void> {
    const [first, ...rest] = this.definitions;
    if (!first || this.state.kind === "starting") return;
    this.state = { kind: "starting", name: first.name };
    this.seen.clear();
    try {
      const shown = await this.ensure(first);
      // The others (an API the page calls) start too, but the page does not wait for them.
      await Promise.all(rest.map((def) => this.ensure(def)));
      const status = this.seen.get(shown.id) ?? shown.status;
      const ready = status.state === "ready" ? status : await this.until(shown.id);
      if (ready.state !== "ready") {
        this.state = {
          kind: "failed",
          message: `${first.name} stopped before it was ready. Its output is in Servers.`,
        };
        return;
      }
      await this.show(first.port);
      this.state = { kind: "idle" };
    } catch (err) {
      this.state = {
        kind: "failed",
        message: err instanceof CoreError ? err.error.message : err instanceof Error ? err.message : String(err),
      };
    }
  }

  /** The running server of `def`, started if none runs. */
  private async ensure(def: ServerDef): Promise<ServerInfo> {
    const running = this.servers
      .filter((s) => s.name === def.name && (s.status.state === "starting" || s.status.state === "ready"))
      .at(-1);
    if (running) return running;
    const { project, session } = this;
    const reply = await this.transport.call({
      method: "servers.start",
      params: { project, name: def.name, work_dir: session },
    });
    // Without a sandbox the person sees the command first, in Servers.
    if (reply.type === "servers.confirm") throw new Error(`Start ${def.name} in Servers to see its command first.`);
    const data = reply.data;
    this.servers = [...this.servers.filter((s) => s.id !== data.id), data];
    return data;
  }

  /** Resolves with the server's next status that is not `starting`. */
  private until(id: ServerId): Promise<ServerStatus> {
    return new Promise((done) => (this.waiting = { id, done }));
  }

  /** Brings the page on `port` up in the browser pane: the one open already, or a new one. */
  private async show(port: number): Promise<void> {
    const url = `http://localhost:${port}/`;
    const open = this.browsers.of(this.session).find((p) => p.url.startsWith(url));
    const page = open ?? (await this.browsers.open(this.session, url));
    if (!page) throw new Error("The agent's browser cannot run here.");
    this.browsers.reveal(this.session, page.id);
  }

  private apply(event: CoreEvent): void {
    if (event.type !== "servers.status" || event.data.project !== this.project) return;
    const { id, status } = event.data;
    this.servers = this.servers.map((s) => (s.id === id ? { ...s, status } : s));
    if (this.state.kind === "starting") this.seen.set(id, status);
    const waiting = this.waiting;
    if (waiting?.id === id && status.state !== "starting") {
      this.waiting = null;
      waiting.done(status);
    }
  }
}
