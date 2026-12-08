// The words for a task's model, effort and context (docs/specs/model-effort.md):
// one quiet word in the task's header, and why in its menu.

import type { AgentContext, AgentEffort, AgentModel, Level, LevelPick, SessionInfo, TurnUsage } from "../lib/protocol";

export const MODEL_NAMES: Record<AgentModel, string> = {
  fable: "Fable",
  opus: "Opus",
  sonnet: "Sonnet",
  haiku: "Haiku",
};
export const EFFORT_NAMES: Record<AgentEffort, string> = {
  low: "Low",
  medium: "Medium",
  high: "High",
  xhigh: "Extra high",
  max: "Max",
};
export const CONTEXT_NAMES: Record<AgentContext, string> = {
  auto: "Auto",
  long: "Long",
  compact_early: "Compact early",
};

/** What a session asks for. */
export function levelOf(info: SessionInfo): Level {
  return {
    ...(info.model ? { model: info.model } : {}),
    ...(info.effort ? { effort: info.effort } : {}),
    ...(info.context_size && info.context_size !== "auto" ? { context: info.context_size } : {}),
  };
}

/** "Sonnet · medium", "Opus · long", "Default model". */
export function levelWord(level: Level): string {
  const words = [level.model ? MODEL_NAMES[level.model] : "Default model"];
  if (level.effort) words.push(EFFORT_NAMES[level.effort].toLowerCase());
  if (level.context === "long") words.push("long");
  return words.join(" · ");
}

/** "claude-opus-5-5" is "Opus 5.5", "claude-sonnet-4-5-20250929" "Sonnet 4.5"; another name stays as the agent said it. */
function modelName(id: string): string {
  const m = /^claude-([a-z]+)-(\d+)(?:-(\d{1,2}))?(?:-\d{8})?(?:\[[^\]]*\])?$/.exec(id);
  if (!m?.[1] || !m[2]) return id;
  const name = m[1].charAt(0).toUpperCase() + m[1].slice(1);
  return m[3] ? `${name} ${m[2]}.${m[3]}` : `${name} ${m[2]}`;
}

/**
 * The words under a message field, as Claude's own box says them: the model
 * by the name it runs under ("Opus 5.5") and, quieter, the effort ("High").
 * `running` is the model the agent said it started with; it names the model
 * only when nobody chose one, or when it is the one chosen.
 */
export function runWords(level: Level, running?: string): { model: string; effort: string | null } {
  const ran = running ? modelName(running) : null;
  const chosen = level.model ? MODEL_NAMES[level.model] : null;
  const model = ran && (!chosen || ran.startsWith(chosen)) ? ran : (chosen ?? "Default model");
  const effort = [level.effort ? EFFORT_NAMES[level.effort] : null, level.context === "long" ? "long" : null]
    .filter((w) => w !== null)
    .join(" · ");
  return { model, effort: effort || null };
}

/** Who chose it and why, as the menu's first line. */
export function whyLine(pick: LevelPick | undefined): string {
  switch (pick?.by) {
    case "person":
      return "You chose this for the task.";
    case "settings":
      return "Set in Settings › Agents.";
    case "coordinator":
      return pick.why ? `Picked by the Coordinator: ${pick.why}` : "Picked by the Coordinator.";
    case "cap":
      return pick.why
        ? `Held at your ceiling in Settings. The Coordinator asked for more: ${pick.why}`
        : "Your ceiling in Settings.";
    default:
      return "Your account's own model and effort.";
  }
}

/**
 * The header's word for a task: a split task whose parts the Coordinator picks for says "Models per agent" (not
 * "Auto", the access level's name), with each
 * part's level in the menu; otherwise the session's own.
 */
export function taskWord(info: SessionInfo, parts: readonly SessionInfo[]): { word: string; auto: boolean } {
  const fixed = info.pick?.by === "person" || info.pick?.by === "settings";
  const picked = parts.some((p) => p.pick?.by === "coordinator" || p.pick?.by === "cap");
  if (!fixed && picked) return { word: "Models per agent", auto: true };
  return { word: levelWord(levelOf(info)), auto: false };
}

export function tokens(n: number): string {
  if (n >= 1_000_000) return `${Number((n / 1_000_000).toFixed(1))}M`;
  if (n >= 1000) return `${Math.round(n / 1000)}k`;
  return String(n);
}

/** How full the task's context is, "Context: 21k of 1M tokens (2%)"; null when the agent did not say. */
export function contextLine(usage: TurnUsage): string | null {
  const used = usage.context_tokens;
  if (used === undefined) return null;
  const window = usage.context_window;
  if (window === undefined || window <= 0) return `Context: ${tokens(used)} tokens`;
  return `Context: ${tokens(used)} of ${tokens(window)} tokens (${Math.round((used / window) * 100)}%)`;
}
