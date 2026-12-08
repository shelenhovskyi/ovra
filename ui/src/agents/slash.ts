// The `/` menu of a message box (docs/specs/task-commands.md): the person's
// templates, Claude's own commands and the project's commands and skills,
// as pure functions the menu component and its tests share.

import type { CatalogItem } from "../lib/protocol";
import { rank } from "../palette/fuzzy";
import type { Template } from "./prefs.svelte";

/** A project command or skill Claude runs when the message starts with `/name`. */
export type SlashCommand = {
  name: string;
  description: string | null;
  kind: "command" | "skill";
  /** It loads only once the person trusts the project. */
  whenTrusted: boolean;
  /** Written in the project, or only named by the running session (Claude's own, a plugin's). */
  from: "project" | "session";
};

/** Starts a side question (`docs/specs/side-questions.md`), as in Claude Code. */
const ASIDE = "btw";

/** Where the box's text goes: a new task, or the next message of a running Claude session. */
export type SlashPlace = "new" | "reply";

/** Claude's own command, as Ovra offers it; it runs in Claude, or Ovra does what it means (`/model` in a new task). */
export type BuiltIn = {
  name: string;
  detail: string;
  /** The words that may follow, offered once the name is typed. */
  args?: readonly { arg: string; detail: string }[];
  /** The boxes it works in: commands about the conversation need one. */
  places: readonly SlashPlace[];
  /** Shown only while usage displays are on (Settings > Extras): they distract. */
  usage?: true;
};

const MODELS = [
  { arg: "fable", detail: "Most capable" },
  { arg: "opus", detail: "Very capable" },
  { arg: "sonnet", detail: "Fast and capable" },
  { arg: "haiku", detail: "Fastest" },
  { arg: "default", detail: "The account's default" },
] as const;

/**
 * Claude's built-in commands that work in Ovra, checked against `claude -p`
 * with stream-json (Claude Code 2.1.334). Others are interactive only
 * (`/config`, `/login`, `/help`), or Ovra has its own place for them
 * (Settings, the task's menu); `HIDDEN` keeps them out of the menu.
 */
export const BUILT_INS: readonly BuiltIn[] = [
  { name: "clear", detail: "Start the conversation afresh", places: ["reply"] },
  { name: "compact", detail: "Summarize the conversation to free up room", places: ["reply"] },
  { name: "context", detail: "Show what fills the context", places: ["reply"] },
  { name: "model", detail: "Change the model", places: ["new", "reply"], args: MODELS },
  {
    name: "effort",
    detail: "Change how hard Claude thinks",
    places: ["reply"],
    args: [
      { arg: "low", detail: "Quick and direct" },
      { arg: "medium", detail: "Balanced" },
      { arg: "high", detail: "Thinks longest" },
    ],
  },
  { name: "cost", detail: "Show what this conversation used", places: ["reply"], usage: true },
  { name: "init", detail: "Write a CLAUDE.md that explains the project", places: ["new", "reply"] },
  { name: "security-review", detail: "Check the changes for security issues", places: ["new", "reply"] },
];

/**
 * Commands Claude lists that Ovra does not offer: they need Claude's own
 * terminal, do not work in a task, or Ovra has its own place for them.
 */
const HIDDEN = new Set([
  "add-dir",
  "agents",
  "auto-mode-setup",
  "autocompact",
  "bug",
  "color",
  "config",
  "design-consent",
  "design-revoke",
  "doctor",
  "exit",
  "export",
  "fast",
  "feedback",
  "fewer-permission-prompts",
  "focus",
  "heapdump",
  "help",
  "hooks",
  "ide",
  "import",
  "insights",
  "install-github-app",
  "keybindings",
  "list-agents",
  "login",
  "logout",
  "loop",
  "mcp",
  "memory",
  "migrate-installer",
  "output-style",
  "permissions",
  "plugin",
  "plugins",
  "privacy-settings",
  "release-notes",
  "reload-plugins",
  "reload-skills",
  "rename",
  "resume",
  "sandbox",
  "schedule",
  "skill-doctor",
  "status",
  "statusline",
  "team-onboarding",
  "terminal-setup",
  "theme",
  "update-config",
  "upgrade",
  "vim",
  "workflow-launch-exec",
]);

/** Claude's other command about what was spent (`/cost` is a built-in): offered with usage displays only. */
const USAGE = new Set(["usage"]);

/** Claude's built-in commands for a box at `place`; with `usage`, also the ones about usage. */
export function builtIns(place: SlashPlace, usage: boolean): BuiltIn[] {
  return BUILT_INS.filter((b) => b.places.includes(place) && (usage || !b.usage));
}

/**
 * The commands a running Claude session said it knows (its passport), as
 * rows the menu can offer next to `listed`: the ones not listed already,
 * not hidden, and about usage only with `usage`.
 */
export function sessionCommands(names: readonly string[], listed: readonly string[], usage: boolean): SlashCommand[] {
  const taken = new Set([...listed, ...BUILT_INS.map((b) => b.name), ASIDE]);
  const out: SlashCommand[] = [];
  for (const name of names) {
    if (taken.has(name) || HIDDEN.has(name) || name.startsWith("_") || (!usage && USAGE.has(name))) continue;
    taken.add(name);
    out.push({ name, description: null, kind: "command", whenTrusted: false, from: "session" });
  }
  return out;
}

/** The menu's groups, in its order: Claude's commands, the person's own texts, the project's. */
export type SlashGroup = "templates" | "claude" | "project";

export const GROUP_LABELS: Record<SlashGroup, string> = {
  templates: "Templates",
  claude: "Claude",
  project: "This project",
};

type Grouped = { key: string; label: string; detail: string; group: SlashGroup };

export type SlashRow =
  | (Grouped & { kind: "template"; template: Template })
  | (Grouped & { kind: "command"; command: SlashCommand })
  | (Grouped & { kind: "builtin"; builtIn: BuiltIn })
  | (Grouped & { kind: "aside" })
  | { key: string; kind: "arg"; label: string; detail: string; command: string; arg: string };

const ASIDE_ROW: SlashRow = {
  key: "aside",
  kind: "aside",
  group: "claude",
  label: `/${ASIDE}`,
  detail: "Ask without stopping the agent",
};

/** The question after a leading `/btw`, possibly empty; null when the text does not start with it. */
export function asideQuestion(text: string): string | null {
  const found = /^\s*\/btw(?:\s+([\s\S]*))?$/.exec(text);
  return found ? (found[1] ?? "").trim() : null;
}

/** Enough for every built-in and a few of the project's own; the menu scrolls. */
const MAX_ROWS = 24;

/**
 * The typed `/query` when the box starts with `/` and the caret is still in
 * that first word; null otherwise, so a `/` in a path or a sentence stays text.
 */
export function slashQuery(text: string, caret: number): string | null {
  const found = /^\/(\S*)$/.exec(text.slice(0, caret));
  return found ? (found[1] ?? "") : null;
}

/**
 * The command and the typed word after it when the box starts with
 * `/name ` and the caret is in the word that follows; null otherwise.
 */
export function slashArg(text: string, caret: number): { command: string; query: string } | null {
  const found = /^\/([\w:.-]+) (\S*)$/.exec(text.slice(0, caret));
  return found ? { command: found[1] ?? "", query: found[2] ?? "" } : null;
}

/** The menu's rows for the word after `/command `: its arguments, best matches first. */
export function argRows(command: BuiltIn, query: string): SlashRow[] {
  return rank(command.args ?? [], (a) => a.arg, query).map(({ item }) => ({
    key: `arg ${command.name} ${item.arg}`,
    kind: "arg",
    label: item.arg,
    detail: item.detail,
    command: command.name,
    arg: item.arg,
  }));
}

/** The catalog's commands and skills that Claude sessions in Ovra load, by name. */
export function slashCommands(items: readonly CatalogItem[]): SlashCommand[] {
  const seen = new Set<string>();
  const out: SlashCommand[] = [];
  for (const item of items) {
    if (item.kind !== "command" && item.kind !== "skill") continue;
    if (!item.agents.includes("claude") || item.loads === "not_in_ovra") continue;
    const name = item.name.replace(/^\//, "");
    // A name with a space could not be typed as one command.
    if (!name || /\s/.test(name) || seen.has(name)) continue;
    seen.add(name);
    out.push({
      name,
      description: item.description,
      kind: item.kind,
      whenTrusted: item.loads === "when_trusted",
      from: "project",
    });
  }
  return out;
}

function firstLine(text: string): string {
  const line = text.trim().split("\n", 1)[0] ?? "";
  return line.length > 80 ? `${line.slice(0, 79)}…` : line;
}

/** What a box offers besides the typed query. */
export type SlashOffer = {
  templates: readonly Template[];
  /** The project's commands and skills, then the ones the session knows. */
  commands: readonly SlashCommand[];
  /** Claude's own commands for this box. */
  builtIns?: readonly BuiltIn[];
  /** `/btw`: the agent works and can answer a side question. */
  aside?: boolean;
};

/**
 * The menu's rows for `query`, by group: Claude's (`/btw` first when
 * offered and it matches, its commands, the ones the session knows), then
 * templates, then the project's, best matches first in each.
 */
export function slashRows(query: string, offer: SlashOffer): SlashRow[] {
  const ownRows: SlashRow[] = rank(offer.templates, (t) => t.name, query, MAX_ROWS).map(({ item }) => ({
    key: `template ${item.id}`,
    kind: "template",
    group: "templates",
    label: item.name,
    detail: firstLine(item.text),
    template: item,
  }));
  const builtInRows: SlashRow[] = rank(offer.builtIns ?? [], (b) => b.name, query, MAX_ROWS).map(({ item }) => ({
    key: `builtin ${item.name}`,
    kind: "builtin",
    group: "claude",
    label: `/${item.name}`,
    detail: item.detail,
    builtIn: item,
  }));
  const commandRows: SlashRow[] = rank(offer.commands, (c) => c.name, query, MAX_ROWS).map(({ item }) => ({
    key: `command ${item.name}`,
    kind: "command",
    group: item.from === "project" ? "project" : "claude",
    label: `/${item.name}`,
    detail: item.description ?? (item.kind === "skill" ? "Skill" : "Command"),
    command: item,
  }));
  const asideRows = offer.aside && rank([ASIDE], (name) => name, query, 1).length > 0 ? [ASIDE_ROW] : [];
  const rows = [...asideRows, ...ownRows, ...builtInRows, ...commandRows];
  // Each group in one piece, best matches first within it.
  const order: SlashGroup[] = ["claude", "templates", "project"];
  return order.flatMap((group) => rows.filter((r) => r.kind !== "arg" && r.group === group)).slice(0, MAX_ROWS);
}

/**
 * The box's text once `row` is picked: the typed `/query` becomes the
 * template's text or `/name `, and what followed it stays.
 */
export function applyRow(row: SlashRow, value: string, query: string): { value: string; caret: number } {
  if (row.kind === "arg") {
    // `/model so| rest`: the typed word after the command becomes the argument.
    const rest = value.slice(row.command.length + 2 + query.length).replace(/^[^\S\n]+/, "");
    const head = `/${row.command} ${row.arg}${rest ? " " : ""}`;
    return { value: head + rest, caret: head.length };
  }
  const rest = value.slice(1 + query.length).replace(/^[^\S\n]+/, "");
  if (row.kind === "template") {
    const head = rest ? `${row.template.text} ` : row.template.text;
    return { value: head + rest, caret: head.length };
  }
  const head = `/${row.kind === "aside" ? ASIDE : row.kind === "builtin" ? row.builtIn.name : row.command.name} `;
  return { value: head + rest, caret: head.length };
}

/** The command a text starts with (`/init the docs` gives `init`), if it is one of `names`. */
export function leadingCommand(text: string, names: readonly string[]): string | null {
  const found = /^\/([\w:.-]+)(?:\s|$)/.exec(text.trimStart());
  const name = found?.[1];
  return name !== undefined && names.includes(name) ? name : null;
}
