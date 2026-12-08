// Mirrors crates/core/src/protocol/levels.rs: a Claude session's model, effort and context, who
// picked them and why (`docs/specs/model-effort.md`).

import type { AgentModel } from "./agents";

/** `claude --effort`; ordered from least to most. */
export type AgentEffort = "low" | "medium" | "high" | "xhigh" | "max";

/** `long`: the model's long-context variant (Fable, Opus or Sonnet); `compact_early`: compacts at 200k tokens. */
export type AgentContext = "auto" | "long" | "compact_early";

/** A session's model, effort and context; a missing one is the account's own. */
export type Level = {
  model?: AgentModel;
  effort?: AgentEffort;
  context?: AgentContext;
};

/** The most a task's coordinator may give its parts (Settings > Agents, "Auto, at most"). */
export type Cap = { model: AgentModel; effort: AgentEffort };

/** Who set a session's level: the person (it stays), Settings' "Always", the coordinator, or Settings' ceiling. */
export type LevelBy = "person" | "settings" | "coordinator" | "cap";

export type LevelPick = { by: LevelBy; why?: string };

/** What the person or Settings asked of a task's level, as `orchestration.start` and `coordinator.send` take it. */
export type TaskLevels = {
  /** Every session of the task asks for it; the coordinator's own picks are left out. */
  fixed?: Level;
  /** `fixed` comes from Settings ("Always"). */
  from_settings?: boolean;
  /** Without `fixed`: the most the coordinator may give a part, and what it runs with itself. */
  cap?: Cap;
};
