// The open project's language servers (ADR 0007, docs/specs/lsp.md): loaded
// with `lsp.status`, kept current from `lsp.changed`. One instance per
// transport (`languageServers(transport)`), so the editor's client can report
// which languages it needed a server for. Code navigation is off for every
// language until the person turns it on for that language (as Zed offers an
// extension): a server, even one that is installed, starts only then.

import { SvelteSet } from "svelte/reactivity";
import { unowned } from "../kit/unowned.svelte";
import type { CoreEvent, KnownServer, LspStatus, ProjectId, ServerId, ServerInfo } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** How often the status is asked again while a server is being installed. */
export const INSTALL_CHECK_MS = 3000;
/** When Ovra stops waiting for an install. */
const INSTALL_GIVE_UP_MS = 10 * 60 * 1000;
/** Where the languages whose code navigation offer the person turned down are kept. */
const DECLINED_KEY = "ovra.lsp.declined";
/** Where the languages the person turned code navigation on for are kept. */
const ON_KEY = "ovra.lsp.on";

function readList(key: string): string[] {
  try {
    const stored: unknown = JSON.parse(localStorage.getItem(key) ?? "[]");
    return Array.isArray(stored) ? stored.filter((l): l is string => typeof l === "string") : [];
  } catch {
    return [];
  }
}

function writeList(key: string, list: Iterable<string>): void {
  try {
    localStorage.setItem(key, JSON.stringify([...list]));
  } catch {
    // Storage off: the choice holds until the window closes.
  }
}

/**
 * Whether a known server's install text is one command that a terminal can
 * run as it is (a package manager's install, nothing chained or expanded),
 * not words such as "install clangd with your system's package manager".
 * Only then does the panel offer Install, which types it into a terminal.
 */
export function runnableInstall({ install, builtin }: { install: string; builtin?: boolean }): boolean {
  if (!builtin) return false;
  const managers =
    /^(rustup component add|npm install -g|pnpm add -g|pipx install|pip install|go install|cargo install|brew install|gem install|dotnet tool install -g)( [\w@./=+][\w@./=+-]*)+$/;
  // Xcode's command line tools (sourcekit-lsp) come through the system's own installer.
  return install === "xcode-select --install" || managers.test(install);
}

export class LanguageServerStatus {
  project = $state<ProjectId | null>(null);
  /** The last `lsp.status` answer, null until one arrives. */
  status = $state<Omit<LspStatus, "servers"> | null>(null);
  /** The project's servers that have not stopped, failed ones with their reason. */
  servers = $state<ServerInfo[]>([]);
  error = $state<string | null>(null);
  /** Languages the editor needed a server for. Servers are found on `PATH`, so this holds for every project. */
  readonly needed = new SvelteSet<string>();
  /** Languages whose server the person is installing in a terminal: checked again until it is found. */
  readonly installing = new SvelteSet<string>();
  /** Languages whose server the person is setting up for this project in a terminal: checked again until it is ready. */
  readonly settingUp = new SvelteSet<string>();
  /** Languages whose missing server the person said not to offer again (kept across restarts). */
  readonly declined = new SvelteSet<string>(readList(DECLINED_KEY));
  /** Languages the person turned code navigation on for (kept across restarts): only their servers start. */
  readonly on = new SvelteSet<string>(readList(ON_KEY));
  private latest = 0;
  private readonly installed = new Set<(language: string) => void>();

  /** Known servers that are not installed. */
  readonly missing = $derived<KnownServer[]>(this.status?.known.filter((k) => k.path === null) ?? []);
  /** Missing servers for languages a file view or the editor needed, unless the person turned the offer down. */
  readonly hints = $derived(this.missing.filter((k) => this.needed.has(k.language) && !this.declined.has(k.language)));
  /**
   * Languages a file view or the editor needed whose navigation is off and
   * one press can turn on: the server is installed, or one command installs it.
   */
  readonly offers = $derived<KnownServer[]>(
    this.status?.known.filter(
      (k) =>
        this.needed.has(k.language) &&
        !this.on.has(k.language) &&
        !this.declined.has(k.language) &&
        (k.path !== null || runnableInstall(k)),
    ) ?? [],
  );

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  /** Shows `project`'s servers; null clears them. */
  async show(project: ProjectId | null): Promise<void> {
    if (project !== this.project) {
      this.status = null;
      this.servers = [];
      this.error = null;
    }
    this.project = project;
    await this.reload();
  }

  async reload(): Promise<void> {
    const project = this.project;
    const mine = ++this.latest;
    if (!project) return;
    try {
      const { data } = await this.transport.call({ method: "lsp.status", params: { project } });
      if (mine !== this.latest) return;
      const { servers, ...rest } = data;
      this.status = rest;
      this.servers = servers.filter((s) => s.state !== "stopped");
      this.error = null;
    } catch (err) {
      if (mine === this.latest) this.error = message(err);
    }
  }

  /**
   * The person runs `language`'s install command in a terminal: the status
   * is asked again every INSTALL_CHECK_MS until its server is found, at
   * most INSTALL_GIVE_UP_MS, and the editor is told so it starts it.
   */
  watchInstall(language: string): void {
    this.poll(
      this.installing,
      language,
      async () => {
        await this.reload();
        return !!this.status?.known.some((k) => k.language === language && k.path !== null);
      },
      () => {
        for (const call of this.installed) call(language);
      },
    );
  }

  /**
   * The person runs a command in a terminal that sets `language`'s server up
   * for this project (a build server for an Xcode project): `ready` is asked
   * every INSTALL_CHECK_MS, at most INSTALL_GIVE_UP_MS, and once it holds,
   * code navigation turns on for the language.
   */
  watchSetup(language: string, ready: () => Promise<boolean>): void {
    this.poll(this.settingUp, language, ready, () => this.turnOn(language));
  }

  private poll(busy: SvelteSet<string>, language: string, ready: () => Promise<boolean>, then: () => void): void {
    // Pressed again (the first try failed): the wait that runs goes on.
    if (busy.has(language)) return;
    busy.add(language);
    const until = Date.now() + INSTALL_GIVE_UP_MS;
    const check = async (): Promise<void> => {
      const done = await ready().catch(() => false);
      if (!busy.has(language)) return;
      if (done) {
        busy.delete(language);
        then();
      } else if (Date.now() >= until) busy.delete(language);
      else setTimeout(() => void check(), INSTALL_CHECK_MS);
    };
    setTimeout(() => void check(), INSTALL_CHECK_MS);
  }

  /** Calls `call` with each language whose server was just installed or turned on; returns a function that stops it. */
  onInstalled(call: (language: string) => void): () => void {
    this.installed.add(call);
    return () => this.installed.delete(call);
  }

  /** Called by the editor or a file view when it wanted a server for `language`: a missing one gets a hint. */
  needServer(language: string): void {
    this.needed.add(language);
  }

  /** The person does not want code navigation for `language` offered again. */
  decline(language: string): void {
    this.declined.add(language);
    writeList(DECLINED_KEY, this.declined);
  }

  /** The person turned code navigation on for `language`: its server starts for the shown file, if it is installed. */
  turnOn(language: string): void {
    this.on.add(language);
    writeList(ON_KEY, this.on);
    for (const call of this.installed) call(language);
  }

  /** The person turned code navigation off for `language`: its running servers stop. */
  async turnOff(language: string): Promise<void> {
    this.on.delete(language);
    writeList(ON_KEY, this.on);
    await Promise.all(this.servers.filter((s) => s.language === language).map((s) => this.stop(s.id)));
  }

  async stop(server: ServerId): Promise<void> {
    await this.transport.call({ method: "lsp.stop", params: { server } });
  }

  private apply(event: CoreEvent): void {
    if (event.type === "info.resync") {
      void this.reload();
      return;
    }
    if (event.type !== "lsp.changed") return;
    const server = event.data.server;
    if (server.project !== this.project) return;
    // A new start for a language replaces its failed server.
    const others = this.servers.filter(
      (s) =>
        s.id !== server.id && !(server.state === "starting" && s.language === server.language && s.state === "failed"),
    );
    if (server.state === "stopped") {
      this.servers = others;
      return;
    }
    // A known server keeps its place in the list.
    this.servers = this.servers.some((s) => s.id === server.id)
      ? this.servers.flatMap((s) => (s.id === server.id ? [server] : others.includes(s) ? [s] : []))
      : [...others, server];
  }
}

function message(err: unknown): string {
  if (err instanceof Error) return err.message;
  if (err && typeof err === "object" && "message" in err) return String((err as { message: unknown }).message);
  return String(err);
}

const instances = new WeakMap<Transport, LanguageServerStatus>();

export function languageServers(transport: Transport): LanguageServerStatus {
  let servers = instances.get(transport);
  if (!servers) {
    servers = unowned(() => new LanguageServerStatus(transport));
    instances.set(transport, servers);
  }
  return servers;
}
