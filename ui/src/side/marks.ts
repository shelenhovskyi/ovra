// The quiet marks on the side rail's buttons besides Agents (owner picked B, 2026-12-08): a small dot at
// the window's edge while something runs there ("live", like a running app in the Dock), a dot at the
// icon's corner for what came since the person last looked ("new") or what waits for them ("waits").
// A button shows none while its tab is open.

import type { AgentMessage, GitOperation, ReviewItem, SessionId } from "../lib/protocol";
import { taskItems, taskReview } from "../review/model";
import type { RailId } from "./model";

export type TabMark = "live" | "new" | "waits";

/** Whether one of an agent's commands runs now: a Bash call with no result yet, in a turn that still runs. */
export function commandRuns(messages: readonly AgentMessage[], busy: boolean): boolean {
  if (!busy) return false;
  // Only the turn that runs, read from its end: a long conversation is not walked on each message.
  const done = new Set<string>();
  for (let i = messages.length - 1; i >= 0; i--) {
    const m = messages[i] as AgentMessage;
    if (m.kind === "turn_end" || m.kind === "user_text") return false;
    if (m.kind === "tool_result") done.add(m.tool_use_id);
    else if (m.kind === "tool_use" && m.name === "Bash" && !done.has(m.id)) return true;
  }
  return false;
}

/** What the task's changes are now, each file with its line counts: a different key means new changes. */
export function changesKey(task: readonly SessionId[], items: readonly ReviewItem[]): string {
  return task
    .flatMap((session) =>
      taskReview(taskItems(session, items), (i) => i.project).files.map(
        (f) => `${f.key}:${f.file.additions}:${f.file.deletions}`,
      ),
    )
    .sort()
    .join("\n");
}

/** What the rail marks, besides Agents (`railMark`): each button's mark, none for those not listed. */
export function railMarks(now: {
  /** The task's changes differ from those the person last saw on Changes. */
  newChanges: boolean;
  /** An agent of the task runs a command or holds a terminal. */
  commands: boolean;
  /** A dev server of the task (on the Coordinator page, of the project) runs. */
  preview: boolean;
  /** A command runs in one of the person's terminals of the project. */
  terminal: boolean;
  /** A simulator the project used runs. */
  simulator: boolean;
  /** A merge, rebase, cherry-pick, revert or bisect stopped half-way in the project. */
  git: GitOperation | null;
}): Partial<Record<RailId, TabMark>> {
  const marks: Partial<Record<RailId, TabMark>> = {};
  if (now.newChanges) marks.changes = "new";
  if (now.commands) marks.commands = "live";
  if (now.preview) marks.preview = "live";
  if (now.terminal) marks.terminal = "live";
  if (now.simulator) marks.simulator = "live";
  if (now.git) marks.git = "waits";
  return marks;
}

const OPERATION: Record<GitOperation, string> = {
  merge: "a merge",
  rebase: "a rebase",
  cherry_pick: "a cherry-pick",
  revert: "a revert",
  bisect: "a bisect",
};

/** The mark read out after the button's name. */
export function tabMarkText(id: RailId, mark: TabMark, git: GitOperation | null = null): string {
  if (mark === "new") return "new changes";
  if (mark === "waits") return git ? `${OPERATION[git]} waits to be finished` : "waits for you";
  return id === "preview" ? "a server runs" : id === "simulator" ? "a simulator runs" : "a command runs";
}
