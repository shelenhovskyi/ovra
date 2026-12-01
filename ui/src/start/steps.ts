// The board's first run (docs/specs/redesign-board.md, G5) in three steps:
// an agent, a project folder, the first task. Each step is done, the one to
// do now, or still to come. Choosing a folder never waits for the agent, so
// a person whose agent broke still reaches their projects.

import type { AgentKind } from "../lib/protocol";

export type StepState = "done" | "now" | "later";

/**
 * The three steps' states. `agent`: whether an agent can take tasks (null
 * while that is not known); `chosen`: whether a folder was chosen here.
 */
export function stepStates(agent: boolean | null, chosen: boolean): [StepState, StepState, StepState] {
  return [agent ? "done" : "now", chosen ? "done" : "now", chosen ? "now" : "later"];
}

/**
 * The agent the first task goes to: Claude when it is ready (with a
 * Coordinator), else the first other agent that is (one worker in a copy,
 * decision D9), else none.
 */
export function firstAgent(claudeReady: boolean, startable: AgentKind[]): AgentKind | null {
  if (claudeReady) return "claude";
  return startable.find((id) => id !== "claude") ?? null;
}
