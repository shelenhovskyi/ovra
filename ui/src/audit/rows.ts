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
  /** Someone's words (a question, a review summary), in quotes. */
  quote: string | null;
  /** How it stands out: refused, needs a look (no sandbox), a person's decision, or plain. */
  tone: "refused" | "warn" | "person" | "plain";
  /** A routine step: folded with its neighbours under "N routine steps". */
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
    case "browser_open":
    case "browser_navigate":
      return { icon: "globe", lead: "Opened", code: str(input.url), quiet: !str(input.url) };
  }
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
    quote: said.quote ?? null,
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
        quote: event.note ?? null,
        tone: event.action === "auto_kept" ? "plain" : "person",
      });
    }
    case "board_entry": {
      const who = authorName(event.author);
      const person = event.author.kind === "person";
      switch (event.what) {
        case "question":
          return row(person ? "person" : "agent", `${who} asked`, {
            quote: event.text,
            tone: person ? "person" : "plain",
          });
        case "answer":
          return row(person ? "person" : "agent", `${who} answered`, {
            quote: event.text,
            tone: person ? "person" : "plain",
          });
        case "note":
          return row(person ? "person" : "agent", `${who} wrote a note`, { quote: event.text, quiet: !person });
        case "claim":
          return row("files", `${who} took files`, { code: event.text, quiet: true });
        case "release":
          return row("files", `${who} gave files back`, { code: event.text, quiet: true });
        case "ovra":
          return row("agent", "Ovra noted", { quote: event.text, quiet: true });
      }
      break;
    }
    case "access_changed":
    case "granted":
    case "revoked":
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
    case "pull_request_opened":
      return row("branch", `Opened pull request #${event.number}`);
    case "coordinator_started_task":
      return row("agent", "Started as a task instead of an answer");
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
      return row("server", describe(entry).title);
    case "extension_failed":
      return row("shield-alert", describe(entry).title, { tone: "warn" });
  }
  return row("info", describe(entry).title);
}

/** A row as the log shows it: `time` and `agent` are empty where the row before says them. */
export type Shown = Row & {
  entry: AuditEntry;
  described: ReturnType<typeof describe>;
  agent: string | null;
  time: string;
};
/** A row, or a run of routine steps folded under its first (`row`, whose words count them). */
type Item = { fold: Shown[] | null; row: Shown };
export type Group = { key: string; title: string; items: Item[] };

type Gathering = {
  /** Fold runs of routine steps (under All; a filter shows what it keeps). */
  fold: boolean;
  /** The task, session or "project" an entry belongs to. */
  groupOf: (entry: AuditEntry) => string;
  titleOf: (key: string, entry: AuditEntry) => string;
  /** Which of a task's agents wrote it, if any. */
  agentOf: (entry: AuditEntry) => string | null;
};

/**
 * Entries (newest first) gathered by task, each task named once in the order
 * of its latest step; in each, runs of routine steps fold into one line, and
 * the time and agent show only where they change.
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
    const several = new Set(rows.map((r) => r.agent).filter((a) => a !== null)).size > 1;
    let lastTime = "";
    let lastAgent: string | null = null;
    const items: Item[] = [];
    for (let i = 0; i < rows.length; ) {
      const row = rows[i] as Shown;
      let end = i + 1;
      if (row.quiet) while (rows[end]?.quiet) end++;
      // One routine step alone reads as itself.
      const run = end - i > 1 ? rows.slice(i, end) : null;
      const agent = run === null && several && row.agent !== lastAgent ? row.agent : null;
      if (run === null && row.agent !== null) lastAgent = row.agent;
      const head = run ? { ...row, lead: `${run.length} routine steps`, code: null, quote: null } : row;
      items.push({ fold: run, row: { ...head, agent, time: row.time === lastTime ? "" : row.time } });
      lastTime = row.time;
      i = end;
    }
    return { ...group, items };
  });
}
