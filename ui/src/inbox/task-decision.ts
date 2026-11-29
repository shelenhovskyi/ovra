// Which reviews a task decides in place (docs/specs/task-view.md): the
// plain ones, where Keep, Discard and Ask for changes need nothing more than
// the diff. Anything that needs a closer look (protected files, git hooks,
// files another agent or the person also changed, a project that moved
// under the copy, several repositories, a pull request, a check that did not
// pass, a file Reviews marks as risky or renamed) goes to Reviews, which has
// the checks and choices for it. The "look closer" warnings come from the
// core per item; TaskDecision asks for them and hands over to Reviews too.

import type { ReviewItem } from "../lib/protocol";
import { sharedFiles } from "./describe";
import { sameRepo } from "./repos";
import { riskReason } from "./risk";

/** More files than this is a review to read in Reviews, not in the task. */
export const MAX_FILES = 8;

export function decidesInTask(item: ReviewItem, items: readonly ReviewItem[]): boolean {
  return (
    item.state === "open" &&
    item.files.length > 0 &&
    item.files.length <= MAX_FILES &&
    item.files.every(
      (f) => f.by === "agent" && !f.protected && !f.blocked && f.kind !== "renamed" && riskReason(f) === null,
    ) &&
    (!item.check || (item.check.state === "passed" && !item.check.stale)) &&
    item.git_changes.length === 0 &&
    !item.git_unchecked &&
    (item.task_repos?.length ?? 0) <= 1 &&
    !item.behind &&
    !item.pull_request &&
    sharedFiles(item, sameRepo(item, items)).size === 0
  );
}

/** "1 file · +12 −3": what the decision is about, in one line. */
export function changeLine(item: ReviewItem): string {
  const added = item.files.reduce((n, f) => n + f.additions, 0);
  const removed = item.files.reduce((n, f) => n + f.deletions, 0);
  return `${item.files.length === 1 ? "1 file" : `${item.files.length} files`} · +${added} −${removed}`;
}
