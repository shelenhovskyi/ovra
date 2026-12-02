// What the task sheet's rail lists (docs/specs/redesign-board.md, T5): the
// task's parts, each with the word its card would say, and the steps of the
// agent's own to-do list. v1 reads Claude's to-do calls from the transcript
// (G1 later gives every agent a plan); other agents show no Steps.

import type { AgentSessions } from "../agents/sessions.svelte";
import type { ApprovalQueue } from "../approvals/queue.svelte";
import { WORD, type Word, word } from "../kit/status";
import type { AgentMessage, AgentStatus, ReviewState } from "../lib/protocol";

export type Step = { text: string; state: "done" | "current" | "todo" };

/** The steps of the last to-do list the agent wrote, or none. */
export function planSteps(messages: AgentMessage[]): Step[] {
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i];
    if (m?.kind !== "tool_use" || m.name !== "TodoWrite") continue;
    const todos = (m.input as { todos?: unknown } | null)?.todos;
    if (!Array.isArray(todos)) return [];
    return todos.flatMap((todo): Step[] => {
      const { content, status } = (todo ?? {}) as { content?: unknown; status?: unknown };
      if (typeof content !== "string" || !content.trim()) return [];
      const state = status === "completed" ? "done" : status === "in_progress" ? "current" : "todo";
      return [{ text: content, state }];
    });
  }
  return [];
}

export type PartRow = { id: string; name: string; word: Word; line: string };

/** One part with the word its card would say: "Working", "Ready for review", "Kept". */
export function partRow(
  id: string,
  name: string,
  status: AgentStatus,
  review: ReviewState | null,
  waitsForApproval: boolean,
): PartRow {
  const shown = word(status, review, waitsForApproval ? "approval" : null);
  return { id, name, word: shown, line: WORD[shown] };
}

const FINISHED: ReadonlySet<Word> = new Set(["ready-for-review", "kept", "discarded", "no-changes", "stopped"]);

/** The header button under 1440: "Parts · 2 of 3", finished of all. */
export function partsLabel(parts: PartRow[]): string {
  const done = parts.filter((p) => FINISHED.has(p.word)).length;
  return `Parts · ${done} of ${parts.length}`;
}

/** The parts of `coordinator`'s task, in the order the core lists them. */
export function taskParts(
  sessions: Pick<AgentSessions, "workers" | "roles" | "byId" | "reviews">,
  approvals: Pick<ApprovalQueue, "pending">,
  coordinator: string,
): PartRow[] {
  return sessions.workers(coordinator).flatMap((id) => {
    const info = sessions.byId.get(id);
    const role = sessions.roles.get(id);
    if (!info || role?.kind !== "worker") return [];
    const asks = approvals.pending.some((r) => r.session === id);
    return [partRow(id, role.name, info.status, sessions.reviews.get(id)?.state ?? null, asks)];
  });
}
