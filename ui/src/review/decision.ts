// The words of the decision bar in a task's sheet (docs/specs/redesign-board.md,
// R4a, R4b): what Keep does, why it waits, and what a decided review says.

import { STATE_LABEL } from "../inbox/describe";
import type { FileChange, Held, ReviewItem, ReviewWarning, ReviewWarningKind } from "../lib/protocol";
import { readLine, type TaskReview } from "./model";

/** From this many files a change is big: the bar says how many were read. */
export const BIG_REVIEW = 10;

/** What Keep does, in plain words, under the buttons. */
export function keepLine(items: readonly ReviewItem[], branch: string | null): string {
  const into = branch ? `your project (branch ${branch})` : "your project";
  if (items.every((i) => i.mode === "direct"))
    return "These changes are already in your folder; Keep accepts them. Nothing is pushed.";
  const only = items.length === 1 ? items[0] : undefined;
  if (only?.commit !== undefined)
    return only.push === true
      ? `Keep commits these changes to ${into} and pushes the branch, as you asked.`
      : `Keep commits these changes to ${into}, as you asked. Nothing is pushed.`;
  return `Keep adds these changes to ${into}. Nothing is pushed.`;
}

/**
 * Why Keep cannot act yet, else null: a task in the person's folder keeps
 * its protected files only once each was on screen (they are already
 * there, and the core refuses Keep without them); the project's check
 * before Keep still reads these changes (ADR 0033).
 */
export function keepWaits(item: ReviewItem, unseen: readonly FileChange[]): string | null {
  if (item.mode !== "direct" || unseen.length === 0)
    return item.checking ? "Checking these changes before Keep…" : null;
  const files = unseen.length === 1 ? "1 file" : `${unseen.length} files`;
  return `Look at ${files} first: ${unseen.length === 1 ? "it can" : "they can"} run code or change agent rules.`;
}

/** The tick for a copy's protected files: what it says, and why it cannot be ticked yet. */
export function protectedTick(
  includable: readonly FileChange[],
  unseen: readonly FileChange[],
): { label: string; waits: string | null } | null {
  if (includable.length === 0) return null;
  const count = includable.length === 1 ? "1 file" : `${includable.length} files`;
  return {
    label: `Also keep ${count} that can run code or change agent rules`,
    waits: unseen.length > 0 ? "Look at them first." : null,
  };
}

/**
 * Whether a decision bar draws for `items`: some are there, and nothing of
 * their task still works (`undecided`, the core would refuse Keep). The bar
 * and every place that opens one in place of a link go by this one rule, so
 * a row never opens onto an empty space.
 */
export function barShows(
  items: readonly ReviewItem[],
  undecided: (session: ReviewItem["session"]) => boolean,
): boolean {
  return (
    items.length > 0 && !items.some((i) => (i.state === "open" || i.state === "published") && undecided(i.session))
  );
}

/** What the failed check said, beside Keep anyway: its reason, or the command that did not pass. */
export function failedLine(item: ReviewItem): string {
  const check = item.check;
  if (!check) return "The check did not pass.";
  return check.detail ? `${check.command}: ${check.detail}` : `${check.command} did not pass.`;
}

/** The item whose check failed, which turns Keep into "Keep anyway". */
export function failedCheck(items: readonly ReviewItem[]): ReviewItem | null {
  return items.find((i) => i.check?.state === "failed" && !i.check.stale) ?? null;
}

const HELD: Record<Exclude<Held["kind"], "clash">, string> = {
  protected: "it changes files that can run code or change agent rules",
  git: "it changes git settings",
  check: "the check has not passed on these changes",
  tests: "it deletes, skips or weakens a test or a check",
  checker: "the check before Keep did not pass",
  push: "Keep pushes it to a new pull request",
};

/** What a warning that held Ovra's keep did, after its file. */
const DID: Record<ReviewWarningKind, string> = {
  test_deleted: "deletes a test",
  test_edited: "changes an assertion",
  assertion_removed: "removes an assertion",
  test_skipped: "skips a test",
  check_silenced: "turns off a lint or type check",
  check_config: "changes how the project is checked",
  key: "looks like a key",
};

/** `site/app.js:4 skips a test`: the file, the line and the rule. */
function warningWhy(w: ReviewWarning): string {
  const place = w.line === undefined ? w.path : `${w.path}:${w.line}${w.old ? " (removed)" : ""}`;
  return `${place} ${DID[w.kind]}`;
}

/**
 * Why Ovra did not keep these changes by itself (docs/specs/auto-keep.md),
 * else null: the first open item's reason.
 */
export function heldLine(items: readonly ReviewItem[]): string | null {
  const held = items.find((i) => i.state === "open" && i.held)?.held;
  if (!held) return null;
  let why: string;
  // The key line above the buttons says it (inbox/KeyLine.svelte).
  if (held.kind === "tests" && held.warning?.kind === "key") return null;
  if (held.kind === "tests" && held.warning) why = warningWhy(held.warning);
  else if (held.kind !== "clash") why = HELD[held.kind];
  else {
    const [one, two, ...rest] = held.files;
    const which = rest.length > 0 || !one ? `${held.files.length} files` : two ? `${one} and ${two}` : one;
    why = `${which} changed in your project too`;
  }
  return `Not kept automatically: ${why}.`;
}

/** What a review that waits for nothing says where the bar's buttons were. */
export function decidedLine(items: readonly ReviewItem[]): string {
  // Ovra's own keep says so (docs/specs/auto-keep.md): the person did not press Keep.
  const label = (i: ReviewItem) =>
    i.auto_kept && i.state === "approved" ? "Kept automatically" : STATE_LABEL[i.state];
  const states = [...new Set(items.map(label))];
  return states.length > 0 ? `${states.join(", ")}.` : "Nothing to review.";
}

/** What the line says beside Show changes, until the changes were on screen. */
export function showFirstLine(review: TaskReview): string {
  const count = review.files.length === 1 ? "1 file changed" : `${review.files.length} files changed`;
  const names = review.repos.flatMap((r) => (r.name ? [r.name] : []));
  const where = names.length > 0 ? ` in ${names.join(" and ")}` : "";
  // Show changes stands beside it: the line does not say what to do.
  return `${count}${where}.`;
}

/** "4 of 30 read." for a big change, else null. */
export function bigReadLine(review: TaskReview, read: ReadonlySet<string>): string | null {
  if (review.files.length < BIG_REVIEW) return null;
  const line = readLine(review, read);
  return line ? `${line}.` : null;
}

/** Keep's words when the agent's `commit` asked Keep to commit (and push) as the person asked: "Keep and commit", "Keep, commit and push". */
export function gitWord(keeps: readonly ReviewItem[]): string {
  const only = keeps.length === 1 ? keeps[0] : undefined;
  if (only?.commit === undefined) return "Keep changes";
  return only.push === true ? "Keep, commit and push" : "Keep and commit";
}
