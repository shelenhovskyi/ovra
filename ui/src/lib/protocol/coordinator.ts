// Mirrors crates/core/src/protocol/coordinator.rs (docs/specs/redesign-list.md).

import type { SessionId } from "./agents";
import type { TaskId } from "./orchestration";
import type { ProjectId } from "./projects";

/** What one line of the Coordinator conversation says. */
export type Said =
  /** The person's message: the prompt of the task it starts. */
  | { kind: "you"; text: string }
  /** A task started for the person's line `reply_to`; its title is its session's name. */
  | { kind: "started"; reply_to: number; task: TaskId; session: SessionId }
  /** The task for the person's line `reply_to` could not start, in words for people. */
  | { kind: "not_started"; reply_to: number; message: string };

export type CoordinatorEntry = {
  /** 1, 2, ... in the order the project's lines were written. */
  id: number;
  /** ms since the Unix epoch. */
  at_ms: number;
} & Said;

export type CoordinatorThread = {
  /** Oldest first; the last 500. */
  entries: CoordinatorEntry[];
  /** The Coordinator's lines written since the person last read it. */
  unread: number;
};

export type CoordinatorRequest =
  /** The conversation so far. A message is sent with `orchestration.start` and `from_coordinator`. */
  | { method: "coordinator.history"; params: { project: ProjectId } }
  /** The person saw every line so far. */
  | { method: "coordinator.read"; params: { project: ProjectId } };

export type CoordinatorResponse = { type: "coordinator.history"; data: CoordinatorThread };

export type CoordinatorResponseFor<M extends CoordinatorRequest["method"]> = M extends "coordinator.history"
  ? CoordinatorResponse
  : { type: "ok" };

/** A line was added, or (`entry` absent) the person read the conversation elsewhere. */
export type CoordinatorEvent = {
  type: "coordinator.message";
  data: { project: ProjectId; entry?: CoordinatorEntry; unread: number };
};
