// One activity-log entry as a row people scan: an icon for its kind, a few
// plain words, the command or path in mono, and whether it is a routine step
// the log folds away (it is still there, one press away). Kept apart from
// the component so every kind is tested without mounting it.

import { spawnedTitle } from "../agents/part-title";
import { authorName } from "../board/describe";
import type { AuditEntry, AuditEvent, ReviewAction } from "../lib/protocol";
import type { IconName } from "../shell/icons";
import { describe, shortWhen, toolLabel } from "./describe";

export type Row = {
  icon: IconName;
  /** Plain words: "Edited", "Started agent docs", "You kept the changes". */
  lead: string;
  /** A command, path or URL, in mono. */
  code: string | null;
  /** Someone's words (a question, a review summary), in quotes, cut to one short line. */
  quote: string | null;
  /** How it stands out: refused, needs a look (no sandbox), a person's decision, or plain. */
  tone: "refused" | "warn" | "person" | "plain";
  /** A routine step: folded with its neighbours under "N more steps". */
  quiet: boolean;
};

/** Input fields that say what a call was about, in the order they are looked for. */
const GIST = [
  "command",
  "file_path",
  "notebook_path",
  "path",
  "url",
  "query",
  "pattern",
  "name",
  "summary",
  "description",
];

function fields(event: Extract<AuditEvent, { kind: "tool_decided" }>): Record<string, unknown> {
  if (event.input.kind === "file") return { file_path: event.input.path };
  try {
    const value: unknown = JSON.parse(event.input.text);
    return value && typeof value === "object" && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

const str = (value: unknown): string | null => (typeof value === "string" && value.trim() !== "" ? value : null);

/** Longest quote a row shows; the whole text is one press away. */
const QUOTE = 56;

/** Someone's words as one short line: the first line, cut at a word. */
export function short(text: string | null | undefined): string | null {
  const line = text?.trim().split("\n")[0]?.replace(/\s+/g, " ").trim();
  if (!line) return null;
  if (line.length <= QUOTE) return line;
  const cut = line.slice(0, QUOTE);
  const space = cut.lastIndexOf(" ");
  return `${(space > QUOTE / 2 ? cut.slice(0, space) : cut).replace(/[\s,.;:]+$/, "")}…`;
}

function gist(input: Record<string, unknown>): string | null {
  for (const key of GIST) {
    const value = str(input[key]);
    if (value) return value;
  }
  const paths = input.paths;
  return Array.isArray(paths) && paths.every((p) => typeof p === "string") ? paths.join(", ") : null;
}

type Said = Pick<Row, "icon" | "lead"> & Partial<Pick<Row, "code" | "quote" | "quiet">>;

/** Claude's own tools: what they did. Reads and searches are routine. */
const CLAUDE: Record<string, Said> = {
  Bash: { icon: "terminal", lead: "" },
  BashOutput: { icon: "terminal", lead: "Read command output", quiet: true },
  KillShell: { icon: "terminal", lead: "Stopped a command", quiet: true },
  Write: { icon: "file", lead: "Wrote" },
  Edit: { icon: "file", lead: "Edited" },
  MultiEdit: { icon: "file", lead: "Edited" },
  NotebookEdit: { icon: "file", lead: "Edited" },
  Read: { icon: "file", lead: "Read", quiet: true },
  Glob: { icon: "search", lead: "Searched", quiet: true },
  Grep: { icon: "search", lead: "Searched", quiet: true },
  LS: { icon: "files", lead: "Listed", quiet: true },
  WebFetch: { icon: "globe", lead: "Fetched" },
  WebSearch: { icon: "globe", lead: "Searched the web" },
  TodoWrite: { icon: "checked", lead: "Updated its to-do list", quiet: true },
};

/** Ovra's own tools for agents (`crates/mcp-server/src/tools.json`) in plain words. */
function ovraTool(name: string, input: Record<string, unknown>): Said | null {
  // A part by the title its coordinator gave it, else its id.
  const agent = spawnedTitle(str(input.title)) ?? str(input.name);
  switch (name) {
    case "spawn_agent":
      return { icon: "agent", lead: agent ? `Started agent ${agent}` : "Started an agent" };
    case "stop_agent":
      return { icon: "agent", lead: "Stopped an agent" };
    case "request_review":
      return { icon: "review", lead: "Asked for review", quote: str(input.summary) };
    case "start_task":
      return { icon: "agent", lead: "Started a task", quote: str(input.task) };
    case "run_long":
    case "term_open":
      return { icon: "terminal", lead: "", code: str(input.command) };
    // What these change shows elsewhere (the steps, a settings question, the review's own entry).
    case "set_steps":
      return { icon: "checked", lead: "Updated its steps", quiet: true };
    case "request_settings_change":
      return { icon: "rules", lead: "Asked to change a setting", quiet: true };
    case "settle_review":
      return { icon: "review", lead: "Settled a review", quiet: true };
    case "push":
      return { icon: "branch", lead: "Pushed", code: str(input.branch) };
    case "open_in_ui":
      return { icon: "file", lead: "Showed you", code: str(input.path) };
    case "list_agents":
      return { icon: "agent", lead: "Checked the agents", quiet: true };
    case "read_output":
      return { icon: "agent", lead: "Read an agent's output", quiet: true };
    case "send_message":
      return { icon: "agent", lead: "Sent a message to an agent", quote: str(input.text), quiet: true };
    case "list_tasks":
      return { icon: "agent", lead: "Checked the other tasks", quiet: true };
    case "read_task":
      return { icon: "agent", lead: "Read another task", quiet: true };
    case "clean_up_copies":
      return { icon: "agent", lead: "Removed finished task copies" };
    case "message_task":
      return { icon: "agent", lead: "Sent a message to another task", quote: str(input.text) };
    // The task board's own entries say these once more, in words: the call is routine.
    case "claim":
      return { icon: "files", lead: "Took files", quiet: true };
    case "release":
      return { icon: "files", lead: "Gave files back", quiet: true };
    case "ask":
      return { icon: "agent", lead: "Asked", quiet: true };
    case "answer":
      return { icon: "agent", lead: "Answered", quiet: true };
    case "post":
      return { icon: "agent", lead: "Wrote a note", quiet: true };
    case "read_board":
      return { icon: "agent", lead: "Read the task board", quiet: true };
    case "server_start":
      return { icon: "server", lead: agent ? `Started server ${agent}` : "Started a server" };
    case "server_stop":
      return { icon: "server", lead: "Stopped a server" };
    case "server_restart":
      return { icon: "server", lead: "Restarted a server" };
    case "server_list":
    case "server_logs":
      return { icon: "server", lead: name === "server_list" ? "Listed servers" : "Read server logs", quiet: true };
    case "logs_read":
      return { icon: "server", lead: "Read the logs", quiet: true };
    case "browser_open":
    case "browser_navigate":
      return { icon: "globe", lead: "Opened", code: str(input.url), quiet: !str(input.url) };
  }
  if (name.startsWith("simulator_")) return { icon: "globe", lead: "Used the simulator", quiet: true };
  return name.startsWith("browser_") ? { icon: "globe", lead: "Used the browser", quiet: true } : null;
}

function toolRow(event: Extract<AuditEvent, { kind: "tool_decided" }>): Row {
  const input = fields(event);
  const person = event.by.kind === "person" || event.by.kind === "phone";
  if (!event.allowed) {
    const what = event.tool === "Bash" ? "" : ` ${toolLabel(event.tool)}`;
    return {
      icon: "shield-alert",
      lead: `Refused${what}`,
      code: gist(input),
      quote: null,
      tone: "refused",
      quiet: false,
    };
  }
  const [prefix, server, ...rest] = event.tool.split("__");
  // Ovra's tools say what matters in their words; any other shows its input's gist.
  const ovra = prefix === "mcp" && server === "ovra" ? ovraTool(rest.join("__"), input) : null;
  const said: Said = CLAUDE[event.tool] ??
    (ovra ? { code: null, ...ovra } : null) ?? {
      icon: "sparkles",
      lead: `Used ${toolLabel(event.tool)}`,
    };
  return {
    icon: said.icon,
    lead: said.lead,
    code: said.code === undefined ? gist(input) : said.code,
    quote: short(said.quote),
    // A step someone said yes to is never routine.
    tone: person ? "person" : "plain",
    quiet: !person && (said.quiet ?? false),
  };
}

const REVIEW: Record<ReviewAction, string> = {
  approved: "You kept the changes",
  partly_approved: "You kept part of the changes",
  rejected: "You discarded the changes",
  undone_reject: "You undid the discard",
  taken: "You took the agent's version",
  undone_take: "You undid taking the agent's version",
  hunk_discarded: "You discarded part of a file",
  undone_discard: "You put a discarded part back",
  undone_keep: "You undid the keep",
  auto_kept: "Kept automatically",
  changes_asked: "You asked for changes",
  coordinator_kept: "The coordinator kept the changes, as you asked",
  coordinator_discarded: "The coordinator discarded the changes, as you asked",
};

const row = (icon: IconName, lead: string, more: Partial<Row> = {}): Row => ({
  icon,
  lead,
  code: null,
  quote: null,
  tone: "plain",
  quiet: false,
  ...more,
});

export function rowOf(entry: AuditEntry): Row {
  const event = entry.event;
  switch (event.kind) {
    case "tool_decided":
      return toolRow(event);
    case "person_command":
      return row("terminal", "You ran", { code: event.command, tone: "person" });
    case "check_ran":
      return row("terminal", "Check ran", { code: event.command });
    case "session_started":
      return event.sandbox
        ? row("agent", "Agent started", { quiet: true })
        : row("shield-alert", "Agent started without a sandbox", { tone: "warn" });
    case "review_decided": {
      const count = (event.files?.length ?? 0) + (event.more_files ?? 0);
      const files = count === 0 ? "" : ` · ${count === 1 ? "1 file" : `${count} files`}`;
      return row(event.action === "auto_kept" ? "check" : "person", `${REVIEW[event.action]}${files}`, {
        quote: short(event.note),
        tone: event.action === "auto_kept" ? "plain" : "person",
      });
    }
    case "board_entry": {
      const who = authorName(event.author);
      const person = event.author.kind === "person";
      switch (event.what) {
        case "question":
          return row(person ? "person" : "agent", `${who} asked`, {
            quote: short(event.text),
            tone: person ? "person" : "plain",
          });
        case "answer":
          return row(person ? "person" : "agent", `${who} answered`, {
            quote: short(event.text),
            tone: person ? "person" : "plain",
          });
        case "note":
          return row(person ? "person" : "agent", `${who} wrote a note`, { quote: short(event.text), quiet: !person });
        case "claim":
          return row("files", `${who} took files`, { code: event.text, quiet: true });
        case "release":
          return row("files", `${who} gave files back`, { code: event.text, quiet: true });
        case "ovra":
          return row("agent", "Ovra noted", { quote: short(event.text), quiet: true });
      }
      break;
    }
    case "access_changed":
    case "granted":
    case "revoked":
    case "agreed":
    case "rule_added":
    case "policy_changed":
    case "trust_changed":
      return row(event.kind === "trust_changed" ? "shield-check" : "rules", describe(entry).title, { tone: "person" });
    case "network_refused":
      return row("shield-alert", "Network refused", { code: event.host, tone: "refused" });
    case "browser_navigation":
      return event.allowed
        ? row("globe", "Browser may open", { code: event.origin, tone: event.by === "person" ? "person" : "plain" })
        : row("shield-alert", "Browser may not open", { code: event.origin, tone: "refused" });
    case "secret_used":
      return row("key", `Used secret ${event.name}`, { code: event.host });
    case "branch_pushed":
      return row("branch", "Pushed", { code: `${event.remote}/${event.branch}` });
    case "branch_merged":
      return row("branch", `Merged ${event.from} into`, { code: event.branch });
    case "pull_request_opened":
      return row("branch", `Opened pull request #${event.number}`);
    case "pull_request_reply_posted":
      return row("branch", `Replied on pull request #${event.number}`);
    case "pull_request_merged":
      return row("branch", `${event.queued ? "Set to merge" : "Merged"} pull request #${event.number}`);
    case "coordinator_started_task":
      return row("agent", "Started a task from your message");
    case "language_server_started":
      return event.sandbox === null
        ? row("shield-alert", `Language server ${event.name} without a sandbox`, { tone: "warn" })
        : row("server", describe(entry).title, { quiet: true });
    case "language_server_stopped":
    case "loopback_granted":
    case "loopback_revoked":
      return row("server", describe(entry).title, { quiet: true });
    case "server_started":
    case "server_stopped":
    case "public_link_closed":
    case "desktop_app_closed":
      return row("server", describe(entry).title);
    case "desktop_app_launched":
      return row("shield-alert", describe(entry).title, { tone: "warn" });
    case "public_link_opened":
      return row("globe", describe(entry).title, { tone: "warn" });
    case "extension_failed":
      return row("shield-alert", describe(entry).title, { tone: "warn" });
  }
  return row("info", describe(entry).title);
}

/** A row as the log shows it: `agent` is empty where the row before says it. */
export type Shown = Row & {
  entry: AuditEntry;
  described: ReturnType<typeof describe>;
  agent: string | null;
  /** Every row says its time; the day only where it changes. */
  time: string;
};
/** A row, or several folded under one line (`row`, whose words count them). */
type Item = { fold: Shown[] | null; row: Shown };
/** `agents`: the task has several agents, so rows say which one. */
/** `look`: its steps worth a look (refused, no sandbox), which "Worth a look" shows above the tasks. */
export type Group = { key: string; title: string; agents: boolean; items: Item[]; look: Shown[] };

type Gathering = {
  /**
   * Under All (owner's pick C, 2026-12-07): steps worth a look go up to
   * "Worth a look", a task keeps what a person decided or said and what left
   * the computer, and the rest folds into one line. A filter shows all it keeps.
   */
  fold: boolean;
  /** The task, session or "project" an entry belongs to. */
  groupOf: (entry: AuditEntry) => string;
  titleOf: (key: string, entry: AuditEntry) => string;
  /** Which of a task's agents wrote it, if any. */
  agentOf: (entry: AuditEntry) => string | null;
};

/** Writes of files one after another by one agent read as one line: "Edited 3 files". */
function together(a: Shown, b: Shown | undefined): boolean {
  return (
    b !== undefined &&
    a.icon === "file" &&
    b.icon === "file" &&
    a.tone === "plain" &&
    b.tone === "plain" &&
    a.lead !== "" &&
    a.lead === b.lead &&
    a.agent === b.agent
  );
}

function bundle(run: Shown[]): Shown {
  const head = run[0] as Shown;
  const files = new Set(run.map((r) => r.code)).size;
  return files === 1
    ? { ...head, lead: `${head.lead} ${run.length} times`, quote: null }
    : { ...head, lead: `${head.lead} ${files} files`, code: null, quote: null };
}

/**
 * Entries (newest first) gathered by task, each task named once in the order
 * of its latest step. In each, every row says its time; the agent shows only
 * where it changes; file writes one after another read as one line; and
 * routine steps fold into one line at the task's end.
 */
export function gather(entries: readonly AuditEntry[], how: Gathering): Group[] {
  const byKey = new Map<string, { key: string; title: string; rows: Shown[] }>();
  for (const entry of entries) {
    const key = how.groupOf(entry);
    let group = byKey.get(key);
    if (!group) {
      group = { key, title: how.titleOf(key, entry), rows: [] };
      byKey.set(key, group);
    }
    const row = rowOf(entry);
    group.rows.push({
      ...row,
      quiet: row.quiet && how.fold,
      entry,
      described: describe(entry),
      agent: how.agentOf(entry),
      time: shortWhen(entry.at_ms),
    });
  }
  return [...byKey.values()].map(({ rows, ...group }) => {
    const agents = new Set(rows.map((r) => r.agent).filter((a) => a !== null)).size > 1;
    let lastDay = "";
    const timed = rows.map((row) => {
      const day = new Date(row.entry.at_ms).toDateString();
      // "Dec 3 21:43" once, then "21:40" for the rest of that day.
      const time = day === lastDay ? row.time.slice(-5) : row.time;
      lastDay = day;
      return { ...row, time };
    });
    const look = how.fold ? timed.filter(worth) : [];
    const rest = timed.filter((r) => !look.includes(r));
    const shown = rest.filter((r) => !r.quiet && (!how.fold || kept(r)));
    const routine = rest.filter((r) => !shown.includes(r));
    let lastAgent: string | null = null;
    const items: Item[] = [];
    for (let i = 0; i < shown.length; ) {
      const row = shown[i] as Shown;
      let end = i + 1;
      while (together(row, shown[end])) end++;
      const run = end - i > 1 ? shown.slice(i, end) : null;
      const agent = agents && row.agent !== lastAgent ? row.agent : null;
      if (row.agent !== null) lastAgent = row.agent;
      items.push({ fold: run, row: { ...(run ? bundle(run) : row), agent } });
      i = end;
    }
    const first = routine[0];
    if (first) {
      const steps = routine.length === 1 ? "1 step" : `${routine.length} steps`;
      const lead = shown.length > 0 || look.length > 0 ? steps.replace(" ", " more ") : steps;
      items.push({ fold: routine, row: { ...first, lead, code: null, quote: null, agent: null, time: "" } });
    }
    return { ...group, agents, items, look };
  });
}

/** A step that asks for a look: refused, or run without a sandbox. */
function worth(row: Shown): boolean {
  return row.tone === "refused" || row.tone === "warn";
}

/** What a task keeps in view under All: what a person decided or said, and what left the computer. */
function kept(row: Shown): boolean {
  return row.tone === "person" || row.quote !== null || left(row.entry.event);
}

/** A push or a pull request: the project's code left the computer. */
function left(event: AuditEvent): boolean {
  if (["branch_pushed", "pull_request_opened", "pull_request_merged", "pull_request_reply_posted"].includes(event.kind))
    return true;
  return event.kind === "tool_decided" && event.allowed && event.tool === "mcp__ovra__push";
}

/** One line of "Worth a look": a step, every entry of it (newest first, each with its task), and where. */
export type Look = { row: Shown; all: { row: Shown; task: string }[]; where: string };

/** The groups' steps worth a look, the same step once, newest first, each with where it happened. */
export function worthALook(groups: readonly Group[]): Look[] {
  const byStep = new Map<string, { row: Shown; task: string }[]>();
  for (const group of groups)
    for (const row of group.look) {
      const key = `${row.lead}\u0000${row.code ?? ""}`;
      byStep.set(key, [...(byStep.get(key) ?? []), { row, task: group.title }]);
    }
  return [...byStep.values()]
    .map((all) => all.sort((a, b) => b.row.entry.seq - a.row.entry.seq))
    .sort((a, b) => (b[0] as { row: Shown }).row.entry.seq - (a[0] as { row: Shown }).row.entry.seq)
    .map((all) => {
      const tasks = new Set(all.map((a) => a.task));
      return {
        row: (all[0] as { row: Shown }).row,
        all,
        where: tasks.size === 1 ? ([...tasks][0] as string) : `${tasks.size} tasks`,
      };
    });
}
