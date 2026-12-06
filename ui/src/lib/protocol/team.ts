// Mirrors crates/core/src/protocol/team.rs: how a project's Coordinator
// works (ADR 0033, docs/specs/coordinator-setup.md).

import type { AgentKind, AgentModel } from "./agents";
import type { AgentEffort } from "./levels";
import type { AccessLevel } from "./policy";
import type { ProjectId } from "./projects";

/** What an agent made from a template does: the task's lead, a part that changes files, a check before Keep, or a part that only reads. */
export type Does = "plans" | "builds" | "checks" | "researches";

/** `project`: `.ovra/agents/<name>.md`, used once the project is trusted; `personal`: kept by Ovra for every project. */
export type Place = "project" | "personal";

/** Who does one kind of work, and how. */
export type Template = {
  /** 1 to 40 of a-z, 0-9 and -. */
  name: string;
  agent?: AgentKind;
  /** Claude only; left out, the lead chooses. */
  model?: AgentModel;
  /** Claude only; left out, the lead chooses. */
  effort?: AgentEffort;
  does?: Does;
  /** At most this level; left out, the task's. Never above the task's. */
  access?: AccessLevel;
  /** When the lead picks it: one line, at most 200 characters. */
  when?: string;
  /** Given to the agent after its role, at most 20 000 characters. */
  instructions?: string;
  skills?: string[];
  /** Another template's name, or `claude`, used when the agent is not ready. */
  fallback?: string;
};

export type Listed = {
  place: Place;
  template: Template;
  /** Why it is not used; left out when it is. */
  problem?: string;
};

export type Exception = { when: string; template: string };

/** Who does what in one project; empty is Claude doing everything, nothing checking before Keep. */
export type Steps = {
  plans?: string;
  parts?: string;
  exceptions?: Exception[];
  checks?: string;
};

export type Pace = "economy" | "standard" | "max";

/** For every project. */
export type Computer = "light" | "balanced" | "most";

export type Setup = {
  templates: Listed[];
  steps: Steps;
  pace: Pace;
  computer: Computer;
  /** The person's "Agents at once" when set; left out, the computer level's. */
  agents_at_once?: number;
  /** Parts may run in Claude's cloud (ADR 0035); left out when off. */
  cloud?: boolean;
};

export type TeamRequest =
  | { method: "team.get"; params: { project: ProjectId } }
  | { method: "team.save_template"; params: { project: ProjectId; place: Place; template: Template } }
  | { method: "team.remove_template"; params: { project: ProjectId; place: Place; name: string } }
  | { method: "team.set_steps"; params: { project: ProjectId; steps: Steps } }
  | { method: "team.set_pace"; params: { project: ProjectId; pace: Pace } }
  /** Refused unless the project's origin is on github.com. */
  | { method: "team.set_cloud"; params: { project: ProjectId; on: boolean } }
  | { method: "team.set_computer"; params: { computer: Computer } };

export type TeamResponse = { type: "team.setup"; data: Setup };

/** `project` left out: every project's setup changed (the computer, a personal template). */
export type TeamEvent = { type: "team.changed"; data: { project?: ProjectId } };

export type TeamResponseFor<M extends TeamRequest["method"]> = M extends "team.get" ? TeamResponse : { type: "ok" };
