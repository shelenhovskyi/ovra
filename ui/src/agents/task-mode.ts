// How the person last started a task in each project ("In this folder",
// "Separate copy", "Split into parts" or "Research") and with which agent,
// kept in the page's storage so a reload keeps the choice.

import type { AgentKind, AgentModel, Capabilities, ProjectId } from "../lib/protocol";

export type TaskMode = "here" | "own" | "split" | "research";

/**
 * Each mode's name and what choosing it means, in the task box's mode menu.
 * Every screen that names a mode (Settings, schedules, approvals) uses these
 * words, so a mode is called the same everywhere (docs/glossary.md).
 */
export const MODE_WORDS: Record<TaskMode, { label: string; more: string }> = {
  here: { label: "In this folder", more: "Changes your files; asks first." },
  own: { label: "Separate copy", more: "Works on a copy; you review." },
  split: { label: "Split into parts", more: "Up to 3 copies; you review." },
  research: { label: "Research", more: "Reads only; changes nothing." },
};

const KEY = "ovra.task-mode.";
const AGENT_KEY = "ovra.task-agent.";
const MODES: TaskMode[] = ["here", "own", "split", "research"];
const AGENTS: AgentKind[] = ["claude", "gemini", "codex"];

function storage(): Storage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    // Storage can be switched off; the form then starts on "In this folder".
    return null;
  }
}

/** The mode last chosen in `project`, "here" when none was. */
export function rememberedMode(project: ProjectId, store = storage()): TaskMode {
  try {
    const kept = store?.getItem(KEY + project);
    return MODES.find((m) => m === kept) ?? "here";
  } catch {
    return "here";
  }
}

/** Keeps `mode` as the one to offer next time in `project`. */
export function rememberMode(project: ProjectId, mode: TaskMode, store = storage()): void {
  try {
    store?.setItem(KEY + project, mode);
  } catch {
    // A full or blocked storage only costs the choice after a reload.
  }
}

/** The agent last chosen in `project`, `claude` when none was. */
export function rememberedAgent(project: ProjectId, store = storage()): AgentKind {
  try {
    const kept = store?.getItem(AGENT_KEY + project);
    return AGENTS.find((a) => a === kept) ?? "claude";
  } catch {
    return "claude";
  }
}

/** Keeps `agent` as the one to offer next time in `project`. */
export function rememberAgent(project: ProjectId, agent: AgentKind, store = storage()): void {
  try {
    store?.setItem(AGENT_KEY + project, agent);
  } catch {
    // As for the mode.
  }
}

/**
 * The modes an agent with `can` may run in (ADR 0011): in this folder only
 * with an enforced policy, Split into parts only as a coordinator with IDE
 * tools, research only Claude's for now. Its own copy always, and only
 * that while another agent's capabilities are not known yet.
 */
export function modesFor(agent: AgentKind, can: Capabilities | undefined): TaskMode[] {
  if (agent === "claude") return MODES;
  if (!can) return ["own"];
  return MODES.filter(
    (m) =>
      m === "own" || (m === "here" && can.enforced_policy) || (m === "split" && can.ide_tools && can.read_only_role),
  );
}

/**
 * Who makes each of `count` attempts at one task (`docs/specs/attempts.md`):
 * the picked agent first, then every other agent that can start, in turn, so
 * different agents try it before one tries twice.
 */
export function attemptAgents(picked: AgentKind, startable: readonly AgentKind[], count: number): AgentKind[] {
  const order = [picked, ...startable.filter((a) => a !== picked)];
  return Array.from({ length: Math.max(1, count) }, (_, i) => order[i % order.length] ?? picked);
}

const MODEL_KEY = "ovra.task-model.";
const MODELS: AgentModel[] = ["opus", "sonnet", "haiku"];

/** The Claude model last chosen in `project`; null for the account's default. */
export function rememberedModel(project: ProjectId, store = storage()): AgentModel | null {
  try {
    const kept = store?.getItem(MODEL_KEY + project);
    return MODELS.find((m) => m === kept) ?? null;
  } catch {
    return null;
  }
}

/** Keeps `model` (null: the account's default) as the one to offer next time in `project`. */
export function rememberModel(project: ProjectId, model: AgentModel | null, store = storage()): void {
  try {
    if (model) store?.setItem(MODEL_KEY + project, model);
    else store?.removeItem(MODEL_KEY + project);
  } catch {
    // As for the mode.
  }
}
