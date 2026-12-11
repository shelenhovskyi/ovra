// What a row of the Needs you list says: the task's word, its title, one
// line of what waits, and for how long. Pure.

import { boxText } from "../approvals/box";
import { describeTool } from "../approvals/describe";
import { LONG_WAIT } from "../home/cards";
import { plainError } from "../kit/plain-error";
import type { Word } from "../kit/status";
import { span } from "../kit/time";
import type { PermissionRequest } from "../lib/protocol";
import { askLines } from "./ask";
import type { Need } from "./queue";

export type RowText = { word: Word; line: string };

function wordOf(need: Need): Word {
  switch (need.kind) {
    case "approval":
      return "wants-approval";
    case "question":
      return "asks-you";
    case "failed":
      return need.what === "check" || need.what === "pr-check"
        ? "check-failed"
        : need.what === "setup"
          ? "setup-failed"
          : "failed";
    case "review":
      return "ready-for-review";
  }
}

function lineOf(need: Need): string {
  switch (need.what) {
    case "tool":
      return boxText({ kind: "tool", request: need.request }).head;
    case "site":
      return `Wants to open ${need.ask.origin}`;
    case "question":
      return need.entry.body.kind === "question" ? `Asks: ${askLines(need.entry.body).title}` : "Asks you something";
    case "plan":
      return "Its plan waits for your approval";
    case "signed-out":
      return "Its account is signed out";
    case "failed":
      return plainError(need.message);
    case "setup":
      return need.allow
        ? "Its copy's setup steps wait for your approval"
        : `Could not set up its copy: ${need.message}`;
    case "check":
      return `The check failed: ${need.review.check?.command ?? ""}`.trim();
    case "pr-check":
      return "A check of its pull request failed";
    case "review": {
      const files = need.review.files.length;
      return files === 1 ? "1 changed file" : `${files} changed files`;
    }
  }
}

export function rowText(need: Need): RowText {
  return { word: wordOf(need), line: lineOf(need) };
}

const KIND_WORDS: Record<Need["kind"], [string, string]> = {
  approval: ["approval", "approvals"],
  question: ["question", "questions"],
  failed: ["failed step", "failed steps"],
  review: ["result to review", "results to review"],
};

/** What a task's row says when several of its entries wait: "3 approvals", "2 questions, 1 approval". */
export function manyLine(all: readonly Need[]): string {
  const counts = new Map<Need["kind"], number>();
  for (const need of all) counts.set(need.kind, (counts.get(need.kind) ?? 0) + 1);
  return [...counts].map(([kind, n]) => `${n} ${KIND_WORDS[kind][n === 1 ? 0 : 1]}`).join(", ");
}

/** "waiting 3 h"; empty when nobody knows since when, or for a wait under an hour. */
export function waited(since: number | null, now: number): string {
  if (since === null || now - since < LONG_WAIT) return "";
  return `waiting ${span(now - since)}`;
}

/**
 * An approval's row in one line (owner, 2026-12-04): what it asks, short —
 * the agent's own words for a command when it gave some, else the call's
 * summary; `whole` is the full request for the row's tooltip. The task's
 * conversation has the rest.
 */
export function askLine(need: Need): { line: string; whole: string } {
  if (need.what === "site")
    return need.ask.script
      ? { line: `Run a script on ${need.ask.origin}`, whole: need.ask.origin }
      : { line: `Open ${need.ask.origin}`, whole: need.ask.origin };
  if (need.what !== "tool") return { line: lineOf(need), whole: "" };
  return toolAsk(need.request);
}

/** A tool request in one line, as `askLine` says it (also the task footer's line for a part's request). */
export function toolAsk(request: PermissionRequest): { line: string; whole: string } {
  const text = boxText({ kind: "tool", request });
  const { action } = describeTool(request.tool, request.input, request.call);
  return { line: text.plain || text.says.trim() || action, whole: text.code || text.brief };
}
