// Mirrors crates/core/src/protocol/logs.rs.

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

export type LogLevel = "debug" | "info" | "warning" | "error";

/** What writes a source's lines. */
export type LogSourceKind = "server" | "browser" | "run" | "device" | "container" | "trace" | "extension";

export type LogSource = {
  /** Unique in the core, such as `server:srv1`. */
  id: string;
  kind: LogSourceKind;
  /** For people: the server's name, the run's description. */
  label: string;
  /** The session whose work it belongs to; missing for the project's own. */
  session?: SessionId;
  /** It writes no more (a stopped server, an ended run). */
  ended?: boolean;
};

export type LogEntry = {
  /** Numbered across all sources, from 1, in the order Ovra got them. */
  n: number;
  source: string;
  at_ms: number;
  level: LogLevel;
  /** One line, without terminal escapes or control characters. */
  text: string;
};

/** Which lines to read. */
export type LogQuery = {
  source?: string;
  /** Only lines of this level or worse. */
  level?: LogLevel;
  /** Only lines containing this text, ignoring case. */
  grep?: string;
  /** The lines after this one, oldest first; without it, the last `limit` lines. */
  since?: number;
  /** At most 500; 100 without it. */
  limit?: number;
};

export type LogsPage = {
  /** Every source of the scope, the ended ones too. */
  sources: LogSource[];
  entries: LogEntry[];
  /** The `since` that continues after this page. */
  next: number;
};

export type LogsRequest =
  /**
   * A task's lines (`session` = its lead or its one worker), or the whole
   * project's without `session`.
   */
  { method: "logs.read"; params: { project: ProjectId; session?: SessionId } & LogQuery };

export type LogsResponse = { type: "logs.page"; data: LogsPage };

export type LogsResponseFor<M extends LogsRequest["method"]> = M extends "logs.read"
  ? Extract<LogsResponse, { type: "logs.page" }>
  : never;
