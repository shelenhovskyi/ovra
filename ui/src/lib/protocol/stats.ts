// Mirrors crates/core/src/protocol/stats.rs (docs/specs/week-overview.md).

import type { SessionId } from "./agents";
import type { TaskId } from "./orchestration";
import type { PolicyRule } from "./policy";
import type { ProjectId } from "./projects";

/** The days of `stats.week`'s heatmap and streak. */
export const HEAT_DAYS = 84;

export type Week = {
  /** Commits of HEAD in the range that touch the project, merges left out. */
  commits: number;
  /** Files those commits changed. */
  files: number;
  /** Lines they added and removed, binary files left out. */
  added: number;
  removed: number;
  /** Reviews whose last decision in the range kept or discarded them. */
  kept: number;
  discarded: number;
  /** The files the most commits in the range touched, most first. */
  most_changed: FileCount[];
  /** The days of the last `HEAT_DAYS` with commits or kept reviews, oldest first. */
  days: DayCount[];
  /** Days in a row with work, ending today or yesterday. */
  streak: number;
  /** More commits were made than Ovra reads; the numbers are short. */
  truncated?: true;
  /** Git could not be read (no repository): only the task numbers count. */
  no_git?: true;
};

export type FileCount = { path: string; commits: number };

/** `day`: days since 1970-01-01 in the person's time; `count`: commits plus kept reviews. */
export type DayCount = { day: number; count: number };

export type LookBack = {
  /** Commands to always allow, most allowed first. */
  allow: AllowSuggestion[];
  /** What the person told agents, newest first. */
  notes: LookNote[];
};

export type AllowSuggestion = {
  /** The newest command the rule covers, as the agent ran it. */
  command: string;
  /** How often the person allowed commands the rule covers. */
  times: number;
  /** The rule `stats.allow` adds. */
  rule: PolicyRule;
};

/** `changes`: the person's words with "Ask for changes"; `denied`: with "Deny and explain"; `discarded`: a review they discarded. */
export type NoteKind = "changes" | "denied" | "discarded";

export type LookNote = { kind: NoteKind; text: string };

export type StatsRequest =
  /** The last `days` (7 or 30); `offset_min`: the person's time zone, minutes east of UTC. */
  | { method: "stats.week"; params: { project: ProjectId; days: 7 | 30; offset_min: number } }
  /** What the last 14 days suggest. */
  | { method: "stats.look_back"; params: { project: ProjectId } }
  /** Adds the rule `stats.look_back` offers for `command`, as "Always allow" would. */
  | { method: "stats.allow"; params: { project: ProjectId; command: string } }
  /** Each task's numbers, oldest first: of `project`, or of all projects. */
  | { method: "stats.tasks"; params: { project?: ProjectId } };

/** What one task spent and how it went (docs/specs/task-numbers.md). */
export type TaskNumbers = {
  task: TaskId;
  project: ProjectId;
  title: string;
  solo: boolean;
  model?: string;
  sessions: SessionId[];
  started_ms: number;
  last_ms: number;
  busy_ms: number;
  agents: number;
  turns: number;
  tokens_in: number;
  tokens_out: number;
  helper_tokens: number;
  cost_micro_usd: number;
  handoffs_down: number;
  handoffs_up: number;
  rework: number;
  person_messages: number;
};

export type StatsResponse =
  | { type: "stats.week"; data: Week }
  | { type: "stats.look_back"; data: LookBack }
  | { type: "stats.tasks"; data: TaskNumbers[] };

export type StatsResponseFor<M extends StatsRequest["method"]> = M extends "stats.week"
  ? Extract<StatsResponse, { type: "stats.week" }>
  : M extends "stats.look_back"
    ? Extract<StatsResponse, { type: "stats.look_back" }>
    : M extends "stats.tasks"
      ? Extract<StatsResponse, { type: "stats.tasks" }>
      : { type: "ok" };
