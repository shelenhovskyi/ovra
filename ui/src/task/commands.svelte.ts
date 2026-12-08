// The person's `!` commands (docs/specs/person-commands.md), per task session
// or per project for the Coordinator's box: the reply box runs one, the
// conversation shows the ones that still wait to go to the agent, are
// running, or were left out since the person's last message. What went to a
// task's agent shows in the transcript as Ovra's note instead; the
// Coordinator's conversation keeps them in place. One instance per transport.

import { SvelteMap } from "svelte/reactivity";
import { consoleBlock } from "../agents/export";
import type { CoreEvent, RunEnd, RunId, RunInfo, RunsAt } from "../lib/protocol";
import type { Transport } from "../lib/transport";

/** A reply that is a command: `!` first, then the command. */
export function commandOf(reply: string): string | null {
  const text = reply.trimStart();
  return text.startsWith("!") ? text.slice(1).trim() : null;
}

/** What a message field shows of a text: a command without its `!` (the field's mode says it), else the text. */
export function fieldText(text: string): string {
  const start = text.trimStart();
  return start.startsWith("!") ? start.slice(1).trimStart() : text;
}

/** Where a run belongs, from the run itself. */
export function atOf(run: RunsAt): RunsAt {
  return "session" in run ? { session: run.session } : { project: run.project };
}

function key(at: RunsAt): string {
  return "session" in at ? `s:${at.session}` : `p:${at.project}`;
}

export class TaskCommands {
  readonly #runs = new SvelteMap<string, RunInfo[]>();
  /** Runs left out before the person's last message: no longer shown. */
  readonly #gone = new Set<string>();
  readonly #loaded = new Set<string>();

  constructor(private readonly transport: Transport) {
    transport.onEvent((event) => this.apply(event));
  }

  /** The runs a task's conversation shows, oldest first: what went is in the transcript. */
  shown(at: RunsAt): RunInfo[] {
    return this.all(at).filter((r) => r.to_agent !== "sent" && !this.#gone.has(`${key(at)}#${r.id}`));
  }

  /** Every run the core still keeps there, oldest first. */
  all(at: RunsAt): RunInfo[] {
    return this.#runs.get(key(at)) ?? [];
  }

  /** The commands run there, newest last, each once: what Up and Down in the box go through. */
  history(at: RunsAt): string[] {
    const seen: string[] = [];
    for (const run of this.all(at)) {
      const at = seen.indexOf(run.command);
      if (at >= 0) seen.splice(at, 1);
      seen.push(run.command);
    }
    return seen;
  }

  /** A command runs there now. */
  running(at: RunsAt): boolean {
    return this.all(at).some((r) => r.state.state === "running");
  }

  /** Reads the runs once, for a window that opened after they started. */
  async load(at: RunsAt): Promise<void> {
    const k = key(at);
    if (this.#loaded.has(k)) return;
    this.#loaded.add(k);
    const answer = await this.transport.call({ method: "shell.list", params: at });
    for (const run of answer.data.runs) this.put(run);
  }

  async run(at: RunsAt, command: string): Promise<void> {
    const answer = await this.transport.call({ method: "shell.run", params: { ...at, command } });
    this.put(answer.data);
  }

  async stop(at: RunsAt, run: RunId): Promise<void> {
    await this.transport.call({ method: "shell.stop", params: { ...at, run } });
  }

  async leaveOut(at: RunsAt, run: RunId): Promise<void> {
    await this.transport.call({ method: "shell.leave_out", params: { ...at, run } });
  }

  /** The person sent a message: what they left out before it is done with. */
  sent(at: RunsAt): void {
    const k = key(at);
    for (const run of this.all(at)) if (run.to_agent === "left_out") this.#gone.add(`${k}#${run.id}`);
    this.#runs.set(k, [...this.all(at)]);
  }

  apply(event: CoreEvent): void {
    if (event.type === "shell.changed") this.put(event.data);
    else if (event.type === "shell.output") {
      const { run, lines } = event.data;
      const k = key(atOf(event.data));
      const runs = this.#runs.get(k);
      if (!runs?.some((r) => r.id === run)) return;
      this.#runs.set(
        k,
        runs.map((r) => (r.id === run ? kept(r, lines) : r)),
      );
    }
  }

  private put(run: RunInfo): void {
    const k = key(atOf(run));
    const runs = this.#runs.get(k) ?? [];
    const at = runs.findIndex((r) => r.id === run.id);
    const next = at < 0 ? [...runs, run] : runs.map((r, i) => (i === at ? run : r));
    this.#runs.set(
      k,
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

/**
 * A finished run as the person pastes it into a ticket: the command and its
 * output in a console block, then how it ended (`Failed, exit 2 · 0.4 s`).
 */
export function runCopy(run: RunInfo): string {
  const block = consoleBlock([`$ ${run.command}`, ...run.lines].join("\n"));
  return run.state.state === "ended" ? `${block}\n${endLine(run.state.end)} · ${took(run.state.ms)}` : block;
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
