// How a policy rule reads to people, and the caveats the spec asks the UI to
// show beside it (docs/specs/security.md, "Policies: auto, ask, deny").

import type { PolicyAction, PolicyRule } from "../lib/protocol";
import { FOLDER_TOOLS, folderProblem } from "./folders";

/** Tools whose `match` is a glob on the path relative to the session's folder. */
const FILE_TOOLS = ["Read", "Edit", "MultiEdit", "Write", "NotebookEdit"];

/** Tool names offered while typing; any other name is allowed too. */
export const KNOWN_TOOLS = [
  "Bash",
  ...FILE_TOOLS,
  "Grep",
  "Glob",
  "WebFetch",
  "WebSearch",
  "Push",
  "StartTask",
  "PublicLink",
  "DatabaseChanges",
  "AgentsInFolder",
  ...FOLDER_TOOLS,
];

/** A branch name the core pushes to (`ref_name` in `crates/core/src/pr.rs`). */
function branchName(name: string): boolean {
  return (
    name.length > 0 &&
    name.length <= 200 &&
    /^[A-Za-z0-9._/-]+$/.test(name) &&
    !/^[-/.]/.test(name) &&
    !/[/.]$/.test(name) &&
    !name.endsWith(".lock") &&
    !["..", "//", "/."].some((part) => name.includes(part))
  );
}

/** A Push match: a remote's name and a branch, or every branch below a folder (`origin ovra/*`), as the core checks it. */
function pushMatch(match: string): boolean {
  const [remote, branch, ...rest] = match.split(" ");
  if (remote === undefined || branch === undefined || rest.length > 0) return false;
  const name = branch.endsWith("/*") ? branch.slice(0, -2) : branch;
  return /^[A-Za-z0-9_][A-Za-z0-9._-]*$/.test(remote) && branchName(name);
}

/** The order in which the core looks at rules: the first action that matches decides. */
const PRECEDENCE: PolicyAction[] = ["deny", "ask", "auto"];

export const ACTIONS: Record<PolicyAction, string> = { deny: "Deny", ask: "Ask", auto: "Auto" };

/** A rule as people read it: `Bash(npm test)`, or `WebFetch` for every call. */
export function ruleText(rule: PolicyRule): string {
  return rule.match === undefined ? rule.tool : `${rule.tool}(${rule.match})`;
}

/** A rule's name in labels: its text, "exactly" for a whole-command rule, and its action. */
export function ruleLabel(rule: PolicyRule): string {
  return `${ruleText(rule)}${rule.exact ? " exactly" : ""} ${rule.action}`;
}

/** The tool a form names: a known tool typed in another case is that tool. */
function toolName(tool: string): string {
  const name = tool.trim();
  return KNOWN_TOOLS.find((t) => t.toLowerCase() === name.toLowerCase()) ?? name;
}

/** Whether rules for `tool` may have a match; the core refuses one for any other tool. */
export function takesMatch(tool: string): boolean {
  const name = toolName(tool);
  return (
    name === "Bash" ||
    name === "WebFetch" ||
    name === "Push" ||
    name === "StartTask" ||
    name === "DatabaseChanges" ||
    FILE_TOOLS.includes(name) ||
    FOLDER_TOOLS.includes(name)
  );
}

/**
 * Whether a rule for `tool` and `action` with a match may match the whole command only: a Bash
 * auto rule. An exact deny or ask would let longer commands past it, so the core refuses one.
 */
export function takesExact(tool: string, action: PolicyAction): boolean {
  return toolName(tool) === "Bash" && action === "auto";
}

/** What `match` means for `tool`, for the field's description. */
export function matchHint(tool: string): string {
  const name = toolName(tool);
  if (name === "Bash")
    return "A command prefix, matched on whole words: npm test also matches npm test -- -u. An Auto rule with Exact command matches only npm test itself.";
  if (FILE_TOOLS.includes(name)) return "A glob on the path inside the folder the agent works in, such as docs/**.";
  if (name === "WebFetch")
    return "One host, such as docs.rs. Deny and Ask also cover its subdomains and URLs whose host is unclear; Auto covers that host only. With a deny rule present, URLs Ovra cannot read, including private addresses such as 192.168.1.1, are denied too.";
  if (name === "Push")
    return "A remote and a branch, such as origin fix-login, or origin ovra/*. A rule ending in /* or without a match lets each worker push to its own branch only; any other branch, and shared ones such as main, are pushed to without asking only by an Auto rule that names them exactly.";
  if (name === "StartTask")
    return "Another project's folder, by its full path. Auto lets this project's agents start tasks there without asking; each task still works in its own copy and waits for your Keep.";
  if (name === "PublicLink")
    return "Takes no match: the rule covers every server of the project. Auto lets agents open public links without asking; anyone with a link reaches its server until it closes.";
  if (name === "AgentsInFolder")
    return "Takes no match. Auto lets agents that Ovra's rules do not hold, such as Gemini and Codex on a Mac without the sandbox, work in your folder; there only their own asking holds them.";
  if (name === "DatabaseChanges")
    return "One remote database as Ovra shows it, such as postgres://app@db.example.com:5432/app. Auto lets agents read and change it without asking; Deny refuses agents that database.";
  if (FOLDER_TOOLS.includes(name))
    return "A folder outside the project, by its full path. Settings > Safety > Folders sets these for you.";
  if (name !== "") return `${name} takes no match: the rule covers every call.`;
  return "Pick a tool to see what it matches.";
}

/** Ovra's own tools, which policies cannot change (the core refuses them). */
const IDE_TOOL_PREFIX = "mcp__ovra__";

export type FormProblem = { field: "tool" | "match"; text: string };

/**
 * Why the core would refuse the rule a form describes, in plain words, and
 * the field to fix, or null. Mirrors the core's check
 * (`crates/core/src/policy.rs`), so the form never sends a rule the core is
 * known to refuse.
 */
export function formProblem(rule: PolicyRule): FormProblem | null {
  const tool = (text: string): FormProblem => ({ field: "tool", text });
  const match = (text: string): FormProblem => ({ field: "match", text });
  if (rule.tool === "") return tool("Choose a tool first.");
  if (rule.tool.startsWith(IDE_TOOL_PREFIX))
    return tool("Ovra's own tools follow their role's rules; a policy cannot change them.");
  if (rule.tool === "StartTask" && rule.match === undefined && rule.action === "auto")
    return match("An Auto StartTask rule names one project's folder.");
  if (rule.tool === "DatabaseChanges")
    return rule.match === undefined || rule.match.trim() === ""
      ? match("Name one database, such as postgres://app@db.example.com:5432/app.")
      : null;
  if (rule.match === undefined || rule.tool === "Bash") return null;
  // The core takes a host as the netproxy writes it; this catches the usual slips only.
  if (rule.tool === "WebFetch")
    return /^[a-z0-9-]+(\.[a-z0-9-]+)*$/.test(rule.match)
      ? null
      : match("Write one host in lower case, such as docs.rs: no scheme, path or wildcard.");
  if (rule.tool === "Push")
    return pushMatch(rule.match)
      ? null
      : match("Write a remote and a branch, such as origin fix-login or origin ovra/*: names only, no URL.");
  if (rule.tool === "StartTask")
    return /^([/\\]|[A-Za-z]:[/\\])/.test(rule.match) && !rule.match.split(/[/\\]/).some((p) => p === "." || p === "..")
      ? null
      : match("Write the other project's folder by its full path, such as /Users/me/product-docs.");
  if (FOLDER_TOOLS.includes(rule.tool)) {
    const problem = folderProblem(rule.match);
    if (problem) return match(problem);
    if (rule.tool === "ReadFolder" && rule.action !== "auto")
      return tool("ReadFolder takes Auto only: without a rule, reading a folder asks.");
    if (rule.tool === "WriteFolder" && rule.action === "ask")
      return tool("WriteFolder takes Auto or Deny: without a rule, writing to a folder asks.");
    return null;
  }
  if (!takesMatch(rule.tool))
    return match(
      `${rule.tool} takes no match: a rule for it covers every call. Clear Match, or choose Bash, WebFetch or a file tool.`,
    );
  const parts = rule.match.split(/[/\\]/);
  if (/^[/\\]/.test(rule.match) || rule.match.includes(":") || parts.some((p) => p === "" || p === "." || p === ".."))
    return match("Write the path inside the agent's folder, such as docs/**: no leading /, no . or .. parts, no :.");
  return null;
}

/** What the form says about the tool typed: a name fixed for her, or one that may never match. */
export function toolNote(tool: string): string | null {
  const name = toolName(tool);
  if (name !== tool.trim()) return `Saved as ${name}: tool names are case-sensitive.`;
  return toolWarning(name);
}

/** Why a tool name may never match, or null: names are matched exactly. */
export function toolWarning(tool: string): string | null {
  const name = tool.trim();
  if (name === "" || KNOWN_TOOLS.includes(name) || name.startsWith("mcp__")) return null;
  const known = KNOWN_TOOLS.find((t) => t.toLowerCase() === name.toLowerCase());
  if (known) return `Tool names match exactly: ${name} never matches ${known}. Write ${known}.`;
  return `Ovra does not know a tool named ${name}, so this rule may never match. Check the spelling.`;
}

/** What holds where Bash and file deny and ask rules do not. */
const BOUNDARY = "The boundary that holds is the sandbox and its network proxy; without a sandbox, nothing does.";

/** What a rule does not promise, in plain words. */
export function caveats(rule: PolicyRule): string[] {
  const notes: string[] = [];
  const warning = toolWarning(rule.tool);
  if (warning) notes.push(warning);
  if (rule.action === "deny") {
    if (rule.tool === "Bash") {
      // A deny with no match refuses every command, however it is written.
      if (rule.match !== undefined) {
        notes.push(
          `Advisory: the same command written another way, such as env ${rule.match}, gets past it. ${BOUNDARY}`,
        );
      }
    } else if (FILE_TOOLS.includes(rule.tool)) {
      notes.push(`Advisory: Grep, Glob or cat in Bash still reach these files. ${BOUNDARY}`);
    } else if (rule.tool !== "Push" && rule.tool !== "StartTask") {
      notes.push("Only this tool is refused; others such as Bash can do the same.");
    }
  }
  if (rule.action === "ask") {
    // An ask with no match asks about every command, however it is written.
    if (rule.tool === "Bash" && rule.match !== undefined) {
      notes.push(
        `Advisory: the same command written another way, such as env ${rule.match}, is not asked about. ${BOUNDARY}`,
      );
    } else if (FILE_TOOLS.includes(rule.tool)) {
      notes.push(`Advisory: Bash commands like cat still reach it. ${BOUNDARY}`);
    }
  }
  if (rule.action === "auto" && rule.tool === "StartTask") {
    notes.push("Each task still works in its own copy of that project and waits for your Keep there.");
  } else if (rule.action === "auto") {
    notes.push(
      "Applies only to an agent in the sandbox with limited network access. Otherwise the call is decided as if this rule were not there.",
    );
    if (rule.tool === "Push") {
      notes.push(
        "A wide rule covers each worker's own branch only; other branches, and shared ones such as main, still ask unless the rule names the branch exactly. Changes to protected files, such as workflows, never go out this way.",
      );
    }
    if (rule.tool === "Bash") {
      const what = rule.match === undefined ? "Every command" : rule.match;
      notes.push(`${what} also runs whatever it calls, such as package.json scripts, and the agent can edit those.`);
    }
  }
  return notes;
}

/** The rules in the order the core looks at them, each with its place in `rules`. */
export function byPrecedence(rules: PolicyRule[]): { rule: PolicyRule; index: number }[] {
  return rules
    .map((rule, index) => ({ rule, index }))
    .sort((a, b) => PRECEDENCE.indexOf(a.rule.action) - PRECEDENCE.indexOf(b.rule.action) || a.index - b.index);
}

/**
 * The rule a form describes: names trimmed, a known tool in its own case, an empty match left out.
 * `exact` counts only for a Bash auto rule with a match.
 */
export function formRule(tool: string, match: string, action: PolicyAction, exact = false): PolicyRule {
  const pattern = match.trim();
  const name = toolName(tool);
  if (pattern === "") return { tool: name, action };
  return exact && takesExact(name, action)
    ? { tool: name, match: pattern, action, exact }
    : { tool: name, match: pattern, action };
}
