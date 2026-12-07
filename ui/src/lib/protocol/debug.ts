// Mirrors crates/core/src/protocol/debug.rs.

import type { SessionId } from "./agents";
import type { ProjectId } from "./projects";

export type DebugMark = {
  session: SessionId;
  /** Relative to the session's folder, `/` between parts. */
  file: string;
  /** From 1. */
  line: number;
  /** The program stands stopped here; otherwise a breakpoint. */
  stopped: boolean;
};

export type DebugRequest =
  /** The marks of the project's agents that debug now. */
  { method: "debug.marks"; params: { project: ProjectId } };

export type DebugResponse = { type: "debug.marks"; data: { marks: DebugMark[] } };

/** An agent of the project placed or took away a breakpoint, its program stopped, went on or ended. */
export type DebugEvent = { type: "debug.changed"; data: { project: ProjectId } };

export type DebugResponseFor<M extends DebugRequest["method"]> = M extends "debug.marks"
  ? Extract<DebugResponse, { type: "debug.marks" }>
  : never;
