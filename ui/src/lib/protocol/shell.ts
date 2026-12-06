// Mirrors crates/core/src/protocol/shell.rs.

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

/** Whose runs: a task's session, or the project Coordinator's conversation (the project's own folder). */
export type RunsAt = { session: SessionId } | { project: ProjectId };

/** Numbered by the core, increasing while it runs. */
export type RunId = number;

/** How a person's `!` command ended. */
export type RunEnd =
  /** It exited with `code`; `null` when a signal ended it. */
  | { kind: "exited"; code: number | null }
  /** The person stopped it. */
  | { kind: "stopped" }
  /** It ran longer than the limit and was killed. */
  | { kind: "timed_out"; after_s: number }
  /** It could not start: no sandbox here, or the sandbox refused it. */
  | { kind: "not_run"; reason: string };

export type RunState = { state: "running" } | { state: "ended"; end: RunEnd; ms: number };

/** Whether a run's output goes to the agent: with the person's next message once it ended, sent, or left out. */
export type ToAgent = "waits" | "sent" | "left_out";

export type RunInfo = RunsAt & {
  id: RunId;
  command: string;
  state: RunState;
  /** The last lines of its output. */
  lines: string[];
  /** Lines dropped from the start of `lines`. */
  dropped: number;
  /** The transcript's `seq` when it started (in the Coordinator's conversation, its last line's id): it shows after that message. */
  after_seq: number;
  started_ms: number;
  to_agent: ToAgent;
};

export type ShellRequest =
  /** Runs `command` in the session's work dir (or the project's folder), in its sandbox where there is one. Answers `shell.run` at once. */
  | { method: "shell.run"; params: RunsAt & { command: string } }
  /** Kills a running command. Answers `ok`. */
  | { method: "shell.stop"; params: RunsAt & { run: RunId } }
  /** Keeps a run's output from the agent. Answers `ok`; `conflict` once it was sent. */
  | { method: "shell.leave_out"; params: RunsAt & { run: RunId } }
  /** The runs there, oldest first. Answers `shell.runs`. */
  | { method: "shell.list"; params: RunsAt };

export type ShellResponse = { type: "shell.run"; data: RunInfo } | { type: "shell.runs"; data: { runs: RunInfo[] } };

export type ShellResponseFor<M extends ShellRequest["method"]> = M extends "shell.run"
  ? Extract<ShellResponse, { type: "shell.run" }>
  : M extends "shell.list"
    ? Extract<ShellResponse, { type: "shell.runs" }>
    : { type: "ok" };

export type ShellEvent =
  /** New lines of a running command: stdout and stderr merged, without line endings. */
  | {
      type: "shell.output";
      data: RunsAt & { run: RunId; lines: string[] };
    }
  /** A run's state or `to_agent` changed; carries the whole run. */
  | { type: "shell.changed"; data: RunInfo };
