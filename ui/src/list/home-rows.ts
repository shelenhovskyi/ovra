// What the Home panel lists (owner's rail design, R3): one row per task that
// waits for the person's answer in any open project, with the Coordinators'
// proposals that wait for Start, then one row per task whose result is ready
// to look at, each in the one Needs you list's walk order (ADR 0022). Pure.

import type { ProjectId } from "../lib/protocol";
import type { Need } from "../needs/queue";

export type HomeAsk =
  | { key: string; need: Need; project: ProjectId | null; text?: undefined }
  | { key: string; need: null; project: ProjectId; text: string };

export function homeRows(
  list: readonly Need[],
  projectOf: (need: Need) => ProjectId | null,
  proposals: readonly { project: ProjectId; proposals: readonly string[] }[],
): { asks: HomeAsk[]; ready: Need[] } {
  const asks: HomeAsk[] = [];
  const ready: Need[] = [];
  const seen = new Set<string>();
  for (const need of list) {
    if (seen.has(need.lead)) continue;
    seen.add(need.lead);
    if (need.kind === "review") ready.push(need);
    else asks.push({ key: need.key, need, project: projectOf(need) });
  }
  for (const { project, proposals: texts } of proposals)
    for (const [i, text] of texts.entries()) asks.push({ key: `proposal:${project}:${i}`, need: null, project, text });
  return { asks, ready };
}

/** The foot's one line: "5 agents working in 3 projects"; empty when none works. */
export function workLine(perProject: readonly number[]): string {
  const agents = perProject.reduce((n, k) => n + k, 0);
  if (agents === 0) return "";
  const projects = perProject.filter((k) => k > 0).length;
  return `${agents} ${agents === 1 ? "agent" : "agents"} working in ${projects} ${projects === 1 ? "project" : "projects"}`;
}
