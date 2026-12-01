// What the board's approval box says (`ApprovalBox.svelte`): one line of what
// the agent wants, the thing itself in mono, the agent's own words marked as
// its claim ("The agent says: ..."), and why the agent's rules ask. Pure.

import type { NavigationAsk } from "../browser/browser.svelte";
import type { Decision, PermissionRequest } from "../lib/protocol";
import { cardBody, type Part } from "./body";
import { describeTool, KEY_TOOL, PUSH_TOOL } from "./describe";

/** What a box asks about: a permission request, or a site the agent's browser wants to open. */
export type Asked = { kind: "tool"; request: PermissionRequest } | { kind: "site"; ask: NavigationAsk };

export type BoxText = {
  /** "Wants to run a command"; `past` after the answer: "Wanted to run a command". */
  head: string;
  past: string;
  /** What it would run, edit, push or open, whole, in mono; empty when `head` says it all. */
  code: string;
  /** The agent's own reason for the step: shown after "The agent says: ". */
  says: string;
  /** Why the agent's rules ask a person rather than deciding, in its words; empty when it gave none. */
  why: string;
};

/** The first line by what the call does, present and past. */
function heads(request: PermissionRequest): [string, string] {
  const kind = request.call?.kind ?? "other";
  if (request.tool === PUSH_TOOL) return ["Wants to push commits", "Wanted to push commits"];
  if (request.tool === KEY_TOOL) return ["Wants to use one of your keys", "Wanted to use one of your keys"];
  switch (kind) {
    case "execute":
      return ["Wants to run a command", "Wanted to run a command"];
    case "edit":
      return ["Wants to change a file", "Wanted to change a file"];
    case "read":
      return ["Wants to read a file", "Wanted to read a file"];
    case "search":
      return ["Wants to search files", "Wanted to search files"];
    case "fetch":
      return ["Wants to open a web page", "Wanted to open a web page"];
    case "subagent":
      return ["Wants to start a helper agent", "Wanted to start a helper agent"];
    default:
      return ["Wants to use a tool", "Wanted to use a tool"];
  }
}

function lines(part: Part): string[] {
  switch (part.kind) {
    case "code":
      return [part.text];
    case "diff":
      return [...part.removed.map((l) => `- ${l}`), ...part.added.map((l) => `+ ${l}`)];
    case "fields":
      return part.fields.map((f) => `${f.label}: ${f.text}`);
    case "note":
      return [part.text];
  }
}

export function boxText(asked: Asked): BoxText {
  if (asked.kind === "site")
    return { head: "Wants to open a site", past: "Wanted to open a site", code: asked.ask.origin, says: "", why: "" };
  return requestText(asked.request);
}

function requestText(request: PermissionRequest): BoxText {
  const summary = describeTool(request.tool, request.input, request.call);
  const [head, past] = heads(request);
  const body = cardBody(request.input, request.call, summary);
  const command = request.call?.kind === "execute" ? request.call.command : undefined;
  // The whole command, never the one-line title; else the object and what the body adds.
  const code = command ?? [summary.object || summary.action, ...body.flatMap(lines)].join("\n");
  // Only a command's description is the agent's own; other notes are Ovra's and go in `code`.
  const says = command === undefined ? "" : (body.find((p) => p.kind === "note")?.text ?? "");
  return { head, past, code, says, why: request.reason?.text ?? "" };
}

/** What Allow says: a key, once allowed, holds for the task (`docs/specs/secrets-consent.md`). */
export function allowLabel(asked: Asked): string {
  if (asked.kind === "site") return "Allow";
  return asked.request.tool === KEY_TOOL ? "Allow for this task" : "Allow once";
}

/** The line in the buttons' place after an answer. */
export function resultText(decision: Decision, asked: Asked): string {
  if (decision === "deny") return "Denied. The agent looks for another way.";
  if (asked.kind === "site") return `Allowed: the agent may open ${asked.ask.origin}.`;
  if (asked.request.tool === KEY_TOOL) return "Allowed for this task.";
  return asked.request.call?.kind === "execute"
    ? "Allowed once. A command that ran cannot be undone."
    : "Allowed once.";
}

/** How many waiting requests would do exactly what `request` does, itself included: they are answered one at a time. */
export function identical(pending: readonly PermissionRequest[], request: PermissionRequest): number {
  const input = JSON.stringify(request.input);
  return pending.filter(
    (r) =>
      r.project === request.project &&
      r.tool === request.tool &&
      r.cwd === request.cwd &&
      JSON.stringify(r.input) === input,
  ).length;
}
