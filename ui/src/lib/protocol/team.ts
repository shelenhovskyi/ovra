// Mirrors crates/protocol/src/team.rs: how a project's Coordinator
// works (ADR 0033, docs/specs/coordinator-setup.md).

import type { AgentKind, AgentModel } from "./agents";
import type { Decides } from "./coordinator";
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

export type Pace = "lite" | "economy" | "standard" | "max" | "ultra";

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
  /** More settings; left out when all are the default. */
  more?: More;
};

/** What the Coordinator does with a task's changes once kept; "nothing" is today's. */
export type AfterKeep = "nothing" | "commit" | "push" | "pull_request";

/** Where a task's work lands (ADR 0045): a pull request where the forge can open one, always one, or Keep. */
export type Lands = "auto" | "pull_request" | "keep";

/** When Ovra merges a task's pull request by itself (ADR 0045); unset asks. */
export type MergeRule = "ask" | "unless_risky" | "when_green";

/** The Coordinator's More settings for one project (spec section 6); each left out is the default. */
/** One change the Coordinator proposes in words (`SET` lines); applied only by the person's Apply. */
export type Setting =
  | { key: "decides"; decides: Decides }
  | { key: "pace"; pace: Pace }
  | { key: "computer"; computer: Computer }
  | { key: "parts"; template?: string }
  | { key: "checks"; template?: string }
  | { key: "reports"; reports: Reports }
  | { key: "quiet"; quiet?: QuietHours }
  | { key: "check_in"; hours?: number }
  | { key: "leave_for_me"; percent?: number }
  | { key: "after_keep"; after_keep: AfterKeep }
  | { key: "lands"; lands?: Lands }
  | { key: "merge"; merge: MergeRule }
  | { key: "at_limit"; template?: string };

/** When the Coordinator says how its tasks go: also each step, when a task settles (default), or finished work once a day. */
export type Reports = "steps" | "ends" | "daily";

/** `HH:MM` each; `to` before `from` spans midnight. */
export type QuietHours = { from: string; to: string };

export type More = {
  /** 10, 20 or 30 percent of the plan's five-hour window. */
  leave_for_me?: number;
  /** When Claude hit its plan's limit, new parts start on this template; left out, they wait. */
  at_limit?: string;
  /** 1, 2 or 4 hours. */
  check_in_after?: number;
  /** At most 8 lines of at most 200 characters. */
  done_means?: string[];
  after_keep?: AfterKeep;
  /** Left out: Ovra's default. */
  lands?: Lands;
  merge?: MergeRule;
  /** Agents' replies to pull request comments go on the server by themselves; off or left out, each waits for Post. */
  replies?: boolean;
  reports?: Reports;
  /** Quiet hours in `time_zone`: news that can wait counts as read and reaches no phone. */
  quiet?: QuietHours;
  /** The person's IANA time zone, for the daily report and quiet hours. */
  time_zone?: string;
};

export type TeamRequest =
  | { method: "team.get"; params: { project: ProjectId } }
  | { method: "team.save_template"; params: { project: ProjectId; place: Place; template: Template } }
  | { method: "team.remove_template"; params: { project: ProjectId; place: Place; name: string } }
  | { method: "team.set_steps"; params: { project: ProjectId; steps: Steps } }
  | { method: "team.set_pace"; params: { project: ProjectId; pace: Pace } }
  /** Refused unless the project's origin is on github.com. */
  | { method: "team.set_cloud"; params: { project: ProjectId; on: boolean } }
  | { method: "team.set_more"; params: { project: ProjectId; more: More } }
  | { method: "team.set_computer"; params: { computer: Computer } };

export type TeamResponse = { type: "team.setup"; data: Setup };

/** `project` left out: every project's setup changed (the computer, a personal template). */
export type TeamEvent = { type: "team.changed"; data: { project?: ProjectId } };

export type TeamResponseFor<M extends TeamRequest["method"]> = M extends "team.get" ? TeamResponse : { type: "ok" };
