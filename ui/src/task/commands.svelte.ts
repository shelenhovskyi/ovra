// The person's `!` commands per session (docs/specs/person-commands.md): the
// reply box runs one, the conversation shows the ones that still wait to go to
// the agent, are running, or were left out since the person's last message.
// What went to the agent shows in the transcript as Ovra's note instead. One
// instance per transport.

import { SvelteMap } from "svelte/reactivity";
import type { CoreEvent, RunEnd, RunId, RunInfo, SessionId } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** A reply that is a command: `!` first, then the command. */
export function commandOf(reply: string): string | null {
  return reply.startsWith("!") ? reply.slice(1).trim() : null;
}

export class TaskCommands {
  readonly bySession = new SvelteMap<SessionId, RunInfo[]>();
  /** Runs left out before the person's last message: no longer shown. */
  readonly #gone = new Set<RunId>();
  readonly #loaded = new Set<SessionId>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  /** The runs the conversation shows, oldest first. */
  shown(session: SessionId): RunInfo[] {
    return (this.bySession.get(session) ?? []).filter((r) => r.to_agent !== "sent" && !this.#gone.has(r.id));
  }

  /** A command of the session runs now. */
  running(session: SessionId): boolean {
    return (this.bySession.get(session) ?? []).some((r) => r.state.state === "running");
  }

  /** Reads the session's runs once, for a window that opened after they started. */
  async load(session: SessionId): Promise<void> {
    if (this.#loaded.has(session)) return;
    this.#loaded.add(session);
    const answer = await this.transport.call({
      method: "shell.list",
      params: { session },
    });
    for (const run of answer.data.runs) this.put(run);
  }

  async run(session: SessionId, command: string): Promise<void> {
    const answer = await this.transport.call({
      method: "shell.run",
      params: { session, command },
    });
    this.put(answer.data);
  }

  async stop(session: SessionId, run: RunId): Promise<void> {
    await this.transport.call({
      method: "shell.stop",
      params: { session, run },
    });
  }

  async leaveOut(session: SessionId, run: RunId): Promise<void> {
    await this.transport.call({
      method: "shell.leave_out",
      params: { session, run },
    });
  }

  /** The person sent a message: what they left out before it is done with. */
  sent(session: SessionId): void {
    for (const run of this.bySession.get(session) ?? []) if (run.to_agent === "left_out") this.#gone.add(run.id);
    this.bySession.set(session, [...(this.bySession.get(session) ?? [])]);
  }

  apply(event: CoreEvent): void {
    if (event.type === "shell.changed") this.put(event.data);
    else if (event.type === "shell.output") {
      const { session, run, lines } = event.data;
      const runs = this.bySession.get(session);
      if (!runs?.some((r) => r.id === run)) return;
      this.bySession.set(
        session,
        runs.map((r) => (r.id === run ? kept(r, lines) : r)),
      );
    }
  }

  private put(run: RunInfo): void {
    const runs = this.bySession.get(run.session) ?? [];
    const at = runs.findIndex((r) => r.id === run.id);
    const next = at < 0 ? [...runs, run] : runs.map((r, i) => (i === at ? run : r));
    this.bySession.set(
      run.session,
      next.sort((a, b) => a.id - b.id),
    );
  }
}

/** Lines kept per run, as the core keeps them. */
const KEPT_LINES = 400;

/** `run` with `lines` added, its oldest lines over [`KEPT_LINES`] dropped. */
function kept(run: RunInfo, lines: string[]): RunInfo {
  const all = [...run.lines, ...lines];
  const over = Math.max(0, all.length - KEPT_LINES);
  return { ...run, lines: over > 0 ? all.slice(over) : all, dropped: run.dropped + over };
}

/** How a run ended, in a few words. */
export function endLine(end: RunEnd): string {
  switch (end.kind) {
    case "exited":
      return end.code === 0 ? "Done" : end.code === null ? "Ended by a signal" : `Failed, exit ${end.code}`;
    case "stopped":
      return "Stopped";
    case "timed_out":
      return `Stopped after ${Math.round(end.after_s / 60)} min`;
    case "not_run":
      return "Not run";
  }
}

/** A run's length for people: `0.4 s`, `38 s`, `2 min`. */
export function took(ms: number): string {
  if (ms < 10_000) return `${(ms / 1000).toFixed(1)} s`;
  if (ms < 120_000) return `${Math.round(ms / 1000)} s`;
  return `${Math.round(ms / 60_000)} min`;
}

const instances = new WeakMap<Transport, TaskCommands>();

export function taskCommands(transport: Transport): TaskCommands {
  let commands = instances.get(transport);
  if (!commands) {
    commands = new TaskCommands(transport);
    instances.set(transport, commands);
  }
  return commands;
}
