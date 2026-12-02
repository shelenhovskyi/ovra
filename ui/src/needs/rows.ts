// What a row of the Needs you list says: the task's word, its title, one
// line of what waits, and for how long. Pure.

import { boxText } from "../approvals/box";
import { LONG_WAIT } from "../home/cards";
import type { Word } from "../kit/status";
import { span } from "../kit/time";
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
          : "stopped";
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
      return need.entry.body.kind === "question" ? `Asks: ${need.entry.body.text}` : "Asks you something";
    case "plan":
      return "Its plan waits for your approval";
    case "signed-out":
      return "Its account is signed out";
    case "failed":
      return `Failed: ${need.message}`;
    case "setup":
      return `Could not set up its copy: ${need.message}`;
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

/** "waiting 3 h"; empty when nobody knows since when, or for a wait under an hour. */
export function waited(since: number | null, now: number): string {
  if (since === null || now - since < LONG_WAIT) return "";
  return `waiting ${span(now - since)}`;
}
