// What the board's approval box says (`ApprovalBox.svelte`): one line of what
// the agent wants, the thing itself in mono, the agent's own words marked as
// its claim ("The agent says: ..."), and why the agent's rules ask. Pure.

import { riskMark } from "../access/levels";
import { LEVEL_NAMES } from "../access/words";
import type { NavigationAsk } from "../browser/browser.svelte";
import type { AccessLevel, AlwaysRefused, Decision, PermissionRequest, PolicyRule, SessionInfo } from "../lib/protocol";
import { READ_FOLDER } from "../policy/folders";
import { cardBody, type Part } from "./body";
import {
  describeTool,
  KEY_TOOL,
  PUSH_TOOL,
  pushScope,
  RUN_BUILD_TOOL,
  START_TASK_TOOL,
  USE_SIMULATOR_TOOL,
} from "./describe";
import { pathScopes } from "./scope";
import { serverLabel } from "./tool-names";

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
  /** In plain words, read first in place of `code`: what a task for another project does; else empty. */
  plain: string;
  /** Folded under "Show brief", word for word: the new task's whole prompt; else empty. */
  brief: string;
  /** A quiet line beside "Show brief": where and at what level that task works; else empty. */
  note: string;
};

/** The first line by what the call does, present and past. */
function heads(request: PermissionRequest): [string, string] {
  const kind = request.call?.kind ?? "other";
  if (request.tool === PUSH_TOOL) return ["Wants to push commits", "Wanted to push commits"];
  if (request.tool === KEY_TOOL) return ["Wants to use one of your keys", "Wanted to use one of your keys"];
  if (request.tool === USE_SIMULATOR_TOOL) return ["Wants to use your simulator", "Wanted to use your simulator"];
  if (request.tool === RUN_BUILD_TOOL)
    return ["Wants to run its build in the simulator", "Wanted to run its build in the simulator"];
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
  if (asked.kind === "site" && asked.ask.script)
    return {
      head: "Wants to run a script where you typed",
      past: "Wanted to run a script where you typed",
      code: asked.ask.origin,
      says: "",
      why: "It could read what you typed on this page.",
      ...NO_TASK,
    };
  if (asked.kind === "site")
    return {
      head: "Wants to open a site",
      past: "Wanted to open a site",
      code: asked.ask.origin,
      says: "",
      why: "",
      ...NO_TASK,
    };
  return requestText(asked.request);
}

const NO_TASK = { plain: "", brief: "", note: "" };

/**
 * A task for another project, said so a person can decide at a glance: the
 * project in the first line, then the asking agent's own summary in the
 * person's language (else the prompt's first line), the prompt itself
 * folded word for word, never rendered (`docs/specs/tasks-in-other-projects.md`).
 */
function startTaskText(request: PermissionRequest): BoxText | null {
  const input = (request.input ?? {}) as Record<string, unknown>;
  const { project, prompt } = input;
  if (typeof project !== "string" || typeof prompt !== "string") return null;
  const opens = input.new_project === true;
  const root = typeof input.root === "string" ? input.root : project;
  const summary = typeof input.summary === "string" ? input.summary.trim() : "";
  const asked = typeof input.access === "string" && input.access in LEVEL_NAMES ? (input.access as AccessLevel) : null;
  const level = asked ? ` at ${LEVEL_NAMES[asked]}` : "";
  return {
    head: opens ? `Wants to open ${project} and start a task there` : `Wants to start a task in ${project}`,
    past: opens ? `Wanted to open ${project} and start a task there` : `Wanted to start a task in ${project}`,
    code: "",
    says: "",
    why: request.reason?.text ?? "",
    plain: summary || firstLine(prompt),
    brief: prompt,
    note: `${opens ? `${root} joins your projects. ` : ""}Works in its own copy${level}.`,
  };
}

/** A prompt's first line without a leading "Task:" or heading marks, for a card that has no summary. */
function firstLine(prompt: string): string {
  const lines = prompt.split("\n").map((l) => l.replace(/^\s*(#+\s*)?(task:\s*)?/i, "").trim());
  return lines.find((l) => l !== "") ?? "";
}

function requestText(request: PermissionRequest): BoxText {
  const task = request.tool === START_TASK_TOOL ? startTaskText(request) : null;
  if (task) return task;
  const summary = describeTool(request.tool, request.input, request.call);
  const [head, past] = heads(request);
  const body = cardBody(request.input, request.call, summary);
  const command = request.call?.kind === "execute" ? request.call.command : undefined;
  // The whole command, never the one-line title; else the object and what the body adds.
  const code = command ?? [summary.object || summary.action, ...body.flatMap(lines)].join("\n");
  // Only a command's description is the agent's own; other notes are Ovra's and go in `code`.
  const says = command === undefined ? "" : (body.find((p) => p.kind === "note")?.text ?? "");
  return { head, past, code, says, why: request.reason?.text ?? "", ...NO_TASK };
}

/** What Allow says: a key, once allowed, holds for the task (`docs/specs/secrets-consent.md`). */
export function allowLabel(asked: Asked): string {
  if (asked.kind === "site" || asked.request.tool === START_TASK_TOOL || asked.request.tool === USE_SIMULATOR_TOOL)
    return "Allow";
  if (asked.request.tool === RUN_BUILD_TOOL) return "Allow for this task";
  return asked.request.tool === KEY_TOOL ? "Allow for this task" : "Allow once";
}

/**
 * The line in the buttons' place after an answer: only where it says what the
 * conversation does not (a scope wider than the call, a saved rule with its
 * Undo). Allow once and Deny say nothing: the step itself shows in the
 * conversation and there is nothing to undo (owner, 2026-12-08).
 */
export function resultText(decision: Decision, asked: Asked): string {
  if (decision === "deny") return "";
  if (asked.kind === "site" && asked.ask.script)
    return `Allowed: the agent may run scripts on ${asked.ask.origin} for this task.`;
  if (asked.kind === "site") return `Allowed: the agent may open ${asked.ask.origin}.`;
  if (asked.request.tool === KEY_TOOL) return "Allowed for this task.";
  if (asked.request.tool === START_TASK_TOOL) return "Allowed. The task works in its own copy of that project.";
  if (asked.request.tool === USE_SIMULATOR_TOOL) return "Allowed: this project's agents use it while it runs.";
  if (asked.request.tool === RUN_BUILD_TOOL) return "Allowed for this task.";
  return "";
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

/**
 * "Always allow" as a box offers it: the rule the core built, what it covers in words, and the wider prefix rule
 * for a command. The button always says "Always allow": what it covers is a line that wraps, so a long
 * command, branch or project name never widens a button (docs/specs/chat-style-a.md, 3).
 */
export type AlwaysOffer = {
  /** What the rule covers ("exactly this command in spark-api"); empty when the note says it. */
  covers: string;
  rule: PolicyRule;
  /** The core's wider rule: a second choice in the menu (a command's prefix rule, every tool of an MCP server). */
  prefix: PolicyRule | null;
  /** The menu's words for the two choices, when they are not a command's. */
  menu?: { exact: string; wider: string; hint: string };
  /** One line beside it on what it means, or empty. */
  note: string;
  /**
   * Saved answers are off and nothing contains the agent: the first press
   * shows the risk and "Turn on saved answers ... and allow" (ADR 0019, D10).
   */
  optIn: boolean;
};

/** Beside "Always allow" for a key: what it means, and where it is undone. */
const KEY_NOTE =
  "Every agent in this project will use this key without asking. You can turn this off in Settings > Keys.";

/** Beside "Always allow" for tasks in another project: where the person takes it back. */
const START_TASK_NOTE =
  "Agents of this project start tasks there without asking. You can turn this off in Settings > Access > Rules.";

/** Beside "Always allow" for a command: the rule covers the command, not what it runs. */
const COMMAND_NOTE = "Runs whatever this project's scripts say.";

/**
 * What "Always allow" offers for `request`, as the core built it (ADR 0019); null when it offers
 * nothing, or for a file the box cannot place inside the agent's folder (the core checks it too).
 * `where`: the repository the rule is saved in.
 */
export function alwaysOffer(request: PermissionRequest, where: string): AlwaysOffer | null {
  const rule = request.always;
  // Offered only with turning saved answers on: not a plain "Always allow".
  if (!rule || request.always_refused) return null;
  const optIn = request.always_needs_saved_answers === true;
  const place = where || "this project";
  if (rule.tool === READ_FOLDER && rule.match)
    return { covers: `reading ${rule.match}`, rule, prefix: null, note: "", optIn };
  if (request.tool === KEY_TOOL) return { covers: "", rule, prefix: null, note: KEY_NOTE, optIn };
  if (request.tool === START_TASK_TOOL) {
    const input = request.input as { project?: unknown } | null;
    const project = input?.project;
    if (typeof project !== "string") return null;
    return { covers: `tasks in ${project}`, rule, prefix: null, note: START_TASK_NOTE, optIn };
  }
  const push = request.tool === PUSH_TOOL && rule.match ? pushScope(rule.match) : null;
  if (push) return { covers: `pushes to ${push.branches} on ${push.remote}`, rule, prefix: null, note: "", optIn };
  const server = mcpServer(rule.tool);
  if (server !== null && rule.tool === request.tool) {
    const wider = request.always_prefix?.tool === `mcp__${server}` ? request.always_prefix : null;
    const name = serverLabel(server);
    return {
      covers: `this tool in ${place}`,
      rule,
      prefix: wider,
      note: "",
      optIn,
      menu: {
        exact: "Exactly this tool",
        wider: `Every ${name} tool`,
        hint: `Also the other tools ${name} has, now and later.`,
      },
    };
  }
  if (request.call?.kind === "execute") {
    // Only an exact rule may be called "exactly this command" (ROUND-3 rule 5).
    if (rule.tool !== "Bash" || !rule.exact) return null;
    return {
      covers: `exactly this command in ${place}`,
      rule,
      prefix: request.always_prefix?.match && !request.always_prefix.exact ? request.always_prefix : null,
      note: COMMAND_NOTE,
      optIn,
    };
  }
  if (!rule.match || pathScopes(request.input, request.cwd ?? null).some((scope) => scope.scope !== "inside"))
    return null;
  return { covers: `${rule.match} in ${place}`, rule, prefix: null, note: "", optIn };
}

/** The line over the buttons that says what "Always allow" covers; empty when its note says it. */
export function coversLine(offer: AlwaysOffer): string {
  return offer.covers ? `Always allow covers ${offer.covers}.` : "";
}

/** The server of another MCP server's tool id (`mcp__xcode__Build` → `xcode`); null for Ovra's own and other names. */
function mcpServer(tool: string): string | null {
  const [prefix, server, ...rest] = tool.split("__");
  if (prefix !== "mcp" || !server || server === "ovra" || rest.join("__") === "") return null;
  return server;
}

const REFUSED: Record<AlwaysRefused, string> = {
  installs: "install or change data",
  changes_data: "install or change data",
  deletes: "delete files",
  network: "use the network",
  interpreter: "run a script or an interpreter",
  git_write: "change git history or branches",
  secret: "name a secret file or a password",
};

/** Why the box offers no "Always allow", from the core's reason; null when it gave none. */
export function refusedLine(request: PermissionRequest): string | null {
  const why = request.always_refused;
  return why ? `Always allow is not offered for commands that ${REFUSED[why]}.` : null;
}

/**
 * The risk the first press of an opt-in "Always allow" shows (`computer`:
 * "this Mac"; `where`: the project whose policy holds the switch). Saved
 * answers are the project's (`Policy.saved_answers`), so it names the project.
 */
export function optInLine(computer: string, where: string): string {
  const place = where || "this project";
  return `${capital(computer)} has no sandbox. This turns on saved answers in ${place}: this answer and the project's other saved rules then run without asking, in every task. Ovra cannot limit what they do.`;
}

/** The second press of an opt-in "Always allow"; `prefix`: the prefix rule's start when that rule was picked. */
export function optInLabel(where: string, prefix: string | null = null): string {
  const what = prefix === null ? "allow" : `allow the prefix rule "${prefix}"`;
  return `Turn on saved answers in ${where || "this project"} and ${what}`;
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** The result line after "Always allow": what now runs without asking, and where. */
export function savedText(offer: AlwaysOffer, prefix: boolean, where: string): string {
  const said = savedRule(offer, prefix, where);
  return offer.optIn ? `${said} Saved answers are on: turn them off in Settings > Access.` : said;
}

function savedRule(offer: AlwaysOffer, prefix: boolean, where: string): string {
  const place = where || "this project";
  if (offer.menu)
    return prefix && offer.prefix
      ? `Allowed and saved: ${offer.menu.wider.charAt(0).toLowerCase()}${offer.menu.wider.slice(1)} now runs in ${place} without asking.`
      : `Allowed and saved: this tool now runs in ${place} without asking.`;
  if (prefix && offer.prefix)
    return `Allowed and saved as a prefix rule: anything that starts with "${offer.prefix.match}" now runs in ${place} without asking.`;
  if (offer.rule.tool === "Bash" && offer.rule.exact)
    return `Allowed and saved: exactly this command now runs in ${place} without asking.`;
  return "Allowed and saved: this now runs without asking.";
}

/** Whether `rule` is the one an "Always allow" saved as `offered` (the core adds its date and mark). */
export function sameRule(rule: PolicyRule, offered: PolicyRule): boolean {
  return (
    rule.tool === offered.tool &&
    rule.match === offered.match &&
    rule.action === offered.action &&
    !!rule.exact === !!offered.exact
  );
}

/**
 * Beside "Always allow" for an agent nothing fully contains: what a saved rule
 * then lets run; null when contained. From the task's risk mark (`riskMark`);
 * the access chip shows only its "Network open" (`taskMark`).
 */
export function uncontainedLine(session: Pick<SessionInfo, "sandbox" | "sandbox_reported">): string | null {
  switch (riskMark(session)) {
    case "No sandbox":
      return "No sandbox. With Always allow, this runs as you without asking.";
    case "Network open":
      return "Its sandbox does not limit the network. With Always allow, this may reach any site without asking.";
    default:
      return null;
  }
}

/**
 * Where the box says the request runs: `runs`, else `where`. A task for another project names that project in its
 * action, so it shows neither: the asking task's folder would read as the new task's.
 */
export function whereShown(asked: Asked, runs: string, where: string): string {
  return asked.kind === "tool" && asked.request.tool === START_TASK_TOOL ? "" : runs || where;
}
