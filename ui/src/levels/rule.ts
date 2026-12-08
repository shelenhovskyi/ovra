// Settings > Agents, "Model and effort" (docs/specs/model-effort.md): how new
// tasks choose a model and effort. Auto lets the Coordinator pick for each part;
// "at most" holds it under a ceiling; "always" gives every task one level.

import type { AgentEffort, AgentModel, TaskLevels } from "../lib/protocol";

export type LevelRule =
  | { kind: "auto" }
  | { kind: "cap"; model: AgentModel; effort: AgentEffort }
  /** `null`: the account's own. */
  | { kind: "always"; model: AgentModel | null; effort: AgentEffort | null };

export const AUTO: LevelRule = { kind: "auto" };

/** Every Claude model a person can pick, strongest first: each picker lists these. */
export const MODELS: readonly AgentModel[] = ["fable", "opus", "sonnet", "haiku"];
export const EFFORTS: readonly AgentEffort[] = ["low", "medium", "high", "xhigh", "max"];

/** Whether `model` has a long-context variant: all but Haiku. */
export function hasLong(model: AgentModel | undefined): boolean {
  return model !== undefined && model !== "haiku";
}

/** A stored rule, or Auto for anything else. */
export function ruleFrom(stored: unknown): LevelRule {
  if (typeof stored !== "object" || stored === null || !("kind" in stored)) return AUTO;
  const model = "model" in stored ? MODELS.find((m) => m === stored.model) : undefined;
  const effort = "effort" in stored ? EFFORTS.find((e) => e === stored.effort) : undefined;
  if (stored.kind === "cap" && model && effort) return { kind: "cap", model, effort };
  if (stored.kind === "always") return { kind: "always", model: model ?? null, effort: effort ?? null };
  return AUTO;
}

/** The `levels` a new Claude task starts with under `rule`; null for Auto and for an "always" that sets nothing. */
export function startLevels(rule: LevelRule): TaskLevels | null {
  switch (rule.kind) {
    case "auto":
      return null;
    case "cap":
      return { cap: { model: rule.model, effort: rule.effort } };
    case "always": {
      if (!rule.model && !rule.effort) return null;
      const fixed = { ...(rule.model ? { model: rule.model } : {}), ...(rule.effort ? { effort: rule.effort } : {}) };
      return { fixed, from_settings: true };
    }
  }
}
