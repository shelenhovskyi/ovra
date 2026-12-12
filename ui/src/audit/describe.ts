// Plain-language lines for audit entries. Kept apart from the component so
// every kind of entry is tested without mounting it.

import { newTasksLevel } from "../access/levels";
import { LEVEL_NAMES } from "../access/words";
import { authorName } from "../board/describe";
import type { AuditEntry, AuditEvent, BoardEntryKind, DecidedBy, NavigationBy, ReviewAction } from "../lib/protocol";

export type Described = {
  /** What happened, e.g. "Allowed Bash". */
  title: string;
  /** Who or what decided, and how the agent ran. */
  detail: string;
  /** The input in one plain line: a command, a path, a summary. */
  input: string | null;
  /** What the log keeps as it is (JSON, hashes), for a "Details" disclosure. */
  raw: string | null;
  /** Refusals and unsandboxed runs stand out. */
  tone: "plain" | "refused" | "warn";
};

/** Claude's tools that change or read files, for the Files filter. */
const FILE_TOOLS = ["Write", "Edit", "MultiEdit", "NotebookEdit", "Read", "Glob", "Grep", "LS"];

/** The log's filters, one row of chips: what each keeps. */
export const FILTERS = {
  all: { label: "All", keeps: () => true },
  commands: {
    label: "Commands",
    keeps: (e: AuditEvent) =>
      (e.kind === "tool_decided" && e.tool === "Bash") || e.kind === "person_command" || e.kind === "check_ran",
  },
  files: { label: "Files", keeps: (e: AuditEvent) => e.kind === "tool_decided" && FILE_TOOLS.includes(e.tool) },
  decisions: { label: "Your decisions", keeps: (e: AuditEvent) => byPerson(e) },
  refused: { label: "Refused", keeps: null },
} as const satisfies Record<string, { label: string; keeps: ((event: AuditEvent) => boolean) | null }>;

export type Filter = keyof typeof FILTERS;

/** What a person decided or did: approvals, reviews, access, rules, trust and their board answers. */
function byPerson(e: AuditEvent): boolean {
  switch (e.kind) {
    case "tool_decided":
      return e.by.kind === "person" || e.by.kind === "phone";
    case "review_decided":
      return e.action !== "auto_kept";
    case "access_changed":
    case "granted":
    case "revoked":
    case "agreed":
    case "policy_changed":
    case "trust_changed":
    case "person_command":
      return true;
    case "rule_added":
      return e.by.kind === "person" || e.by.kind === "phone";
    case "board_entry":
      return e.author.kind === "person";
    case "browser_navigation":
      return e.by === "person";
    default:
      return false;
  }
}

/** Whether the entry passes the filter; Refused keeps refused calls and requests of every kind. */
export function shows(filter: Filter, entry: AuditEntry): boolean {
  const keeps: ((event: AuditEvent) => boolean) | null = FILTERS[filter].keeps;
  return keeps ? keeps(entry.event) : describe(entry).tone === "refused";
}

/** Claude's tools as what they did. */
/** Who closed a public link. */
const CLOSED_BY: Record<string, string> = {
  person: "you stopped it",
  agent: "the agent closed it",
  server: "its server stopped",
  program: "its program stopped",
  session: "the task ended",
};

/** Who ended a desktop app. */
const APP_CLOSED_BY: Record<string, string> = {
  person: "You stopped it",
  agent: "The agent closed it",
  quit: "It quit",
  session: "The task ended",
};

const VERBS: Record<string, string> = {
  Bash: "Ran",
  BashOutput: "Read output",
  KillShell: "Stopped",
  Write: "Wrote",
  Edit: "Edited",
  MultiEdit: "Edited",
  NotebookEdit: "Edited",
  Read: "Read",
  Glob: "Searched",
  Grep: "Searched",
  LS: "Listed",
  WebFetch: "Fetched",
  WebSearch: "Searched web",
};

/** A call as a verb: `Ran` for Bash, `Used` for a tool without one. */
export function verbOf(tool: string): string {
  return VERBS[tool] ?? "Used";
}

/** A call's line after its verb: the input, led by the tool's name when the verb does not say it. */
export function callLine(tool: string, input: string | null): string {
  if (VERBS[tool]) return input ?? "";
  return input ? `${toolLabel(tool)}: ${input}` : toolLabel(tool);
}

const REVIEW: Record<ReviewAction, string> = {
  approved: "kept",
  partly_approved: "partly kept",
  rejected: "discarded",
  undone_reject: "discard undone",
  taken: "replaced with the agent's version",
  undone_take: "replace undone",
  hunk_discarded: "part of a file discarded",
  undone_discard: "discarded part put back",
  undone_keep: "keep undone",
  auto_kept: "kept automatically",
  changes_asked: "sent back with changes asked",
  coordinator_kept: "kept by the coordinator",
  coordinator_discarded: "discarded by the coordinator",
};

const BOARD_ENTRY: Record<BoardEntryKind, string> = {
  claim: "took files",
  release: "gave files back",
  question: "asked",
  answer: "answered",
  note: "wrote a note",
  ovra: "noted",
};

const NAVIGATION_BY: Record<NavigationBy, string> = {
  person: "by a person",
  no_answer: "because nobody answered in time",
  session_ended: "because the agent stopped",
};

function decidedBy(by: DecidedBy): string {
  switch (by.kind) {
    case "person":
      return "by a person";
    case "phone":
      return `by a person on the phone "${by.device}"`;
    case "policy":
      // "quiet mode" is the core's name for the access levels.
      return by.rule === "quiet mode" ? "by the task's access level" : `by the project's policy (${by.rule})`;
    case "role":
      return "by Ovra's rules for its own tools";
    case "session_ended":
      return "because the agent stopped or finished";
  }
}

/** A tool as people read it: `mcp__ovra__request_review` is "Ovra: request review". */
export function toolLabel(tool: string): string {
  const [prefix, server, ...name] = tool.split("__");
  if (prefix !== "mcp" || !server || name.length === 0) return tool;
  return `${server === "ovra" ? "Ovra" : server}: ${name.join(" ").replaceAll("_", " ")}`;
}

/** Input fields that say in one line what a call was about, in the order they are looked for. */
const GIST = ["command", "file_path", "notebook_path", "path", "url", "query", "pattern", "summary", "description"];

/** A tool's JSON input as one plain line, and the JSON itself for the details. */
function toolInput(text: string): { input: string | null; raw: string | null } {
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch {
    // Cut or not JSON: the text is all there is.
    return { input: null, raw: text };
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) return { input: null, raw: text };
  const fields = value as Record<string, unknown>;
  if (Object.keys(fields).length === 0) return { input: null, raw: null };
  const gist = GIST.map((key) => fields[key]).find((v): v is string => typeof v === "string" && v.trim() !== "");
  return { input: gist ?? null, raw: JSON.stringify(value, null, 2) };
}

export function describe(entry: AuditEntry): Described {
  const event = entry.event;
  switch (event.kind) {
    case "session_started": {
      const where = {
        direct: "In the project folder",
        research: "Reading the project folder, changing nothing",
        isolated: "In a separate copy of the project",
      }[event.mode];
      const settings = event.trusted ? "with the project's agent settings" : "without the project's agent settings";
      const sandbox = event.sandbox ? `sandbox ${event.sandbox.name}, network ${event.sandbox.network}` : "no sandbox";
      return {
        title: "Agent started",
        detail: `${where}, ${settings}, ${sandbox}.`,
        input: null,
        raw: null,
        tone: event.sandbox ? "plain" : "warn",
      };
    }
    case "tool_decided": {
      const verb = event.allowed ? "Allowed" : "Refused";
      const shown =
        event.input.kind === "file"
          ? {
              input: event.input.path,
              raw: event.input.sha256 ? `SHA-256 of what it writes: ${event.input.sha256}` : null,
            }
          : toolInput(event.input.text);
      // The level in force says why a step ran without asking; the person's words say why they refused.
      const at = event.level ? `, at Access: ${LEVEL_NAMES[event.level]}` : "";
      const words = event.note ? ` Their reason: “${event.note}”` : "";
      return {
        title: `${verb} ${toolLabel(event.tool)}`,
        detail: `${verb} ${decidedBy(event.by)}${at}.${words}`,
        ...shown,
        tone: event.allowed ? "plain" : "refused",
      };
    }
    case "trust_changed":
      return {
        title: event.trusted ? "Project settings trusted" : "Trust in project settings removed",
        detail: event.trusted ? "Agents load the settings as they were reviewed." : "Agents no longer load them.",
        input: null,
        raw: event.fingerprint ? `Fingerprint of the reviewed settings: ${event.fingerprint}` : null,
        tone: "plain",
      };
    case "policy_changed": {
      const rules = event.policy.rules.map((r) => `${r.action} ${r.tool}${r.match ? ` ${r.match}` : ""}`);
      return {
        title: "Policy changed",
        detail: `Access: ${LEVEL_NAMES[newTasksLevel(event.policy)]}${
          event.policy.unsandboxed ? ", also without a sandbox" : ""
        }. ${rules.length === 0 ? "No rules." : `${rules.length} ${rules.length === 1 ? "rule" : "rules"}.`}`,
        input: rules.length === 0 ? null : rules.join("\n"),
        raw: null,
        tone: "plain",
      };
    }
    case "access_changed":
      return {
        title: `Access set to ${LEVEL_NAMES[event.level]}`,
        detail: `Changed by you from ${event.from ? LEVEL_NAMES[event.from] : "the project's level"}. Its next steps follow the new level.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "granted":
      return {
        title: event.write ? "Allowed to change a folder" : "Allowed to read a folder",
        detail: "Allowed by you for this task, beyond its own folders.",
        input: event.path,
        raw: null,
        tone: "plain",
      };
    case "revoked":
      return {
        title: "Folder taken back",
        detail: "Taken back by you. Its next steps no longer reach it.",
        input: event.path,
        raw: null,
        tone: "plain",
      };
    case "agreed":
      return {
        title: event.item.key === "push_branch" ? "Agreed: pushes to its own branches" : "Agreed: an Ovra tool",
        detail: "Agreed by you for this task: it no longer asks.",
        input: event.item.key === "ovra_tool" ? event.item.name : null,
        raw: null,
        tone: "plain",
      };
    case "rule_added": {
      const { tool, match, action } = event.rule;
      return {
        title: `Rule added: ${tool}${match ? `(${match})` : ""}`,
        detail: `${action === "auto" ? "Always allowed" : action} from an approval, ${decidedBy(event.by)}.`,
        input: `${action} ${tool}${match ? ` ${match}` : ""}`,
        raw: null,
        tone: "plain",
      };
    }
    case "review_decided": {
      const files = event.files ?? [];
      const more = event.more_files ?? 0;
      const count = files.length + more;
      const covered = count === 0 ? "" : ` ${count === 1 ? "1 file" : `${count} files`}.`;
      const words = event.note ? ` Their words: “${event.note}”` : "";
      return {
        title: event.action === "changes_asked" ? "Asked for changes" : `Review ${REVIEW[event.action]}`,
        detail: `Review ${event.review}, ${REVIEW[event.action]}${event.action.startsWith("coordinator_") ? " on the person's words" : " by a person"}.${covered}${words}`,
        input: count === 0 ? null : [...files, ...(more > 0 ? [`and ${more} more`] : [])].join("\n"),
        raw: null,
        tone: "plain",
      };
    }
    case "branch_pushed":
      return {
        title: `Pushed to ${event.remote}/${event.branch}`,
        detail: `The agent's changes of review ${event.review}, pushed with the person's git after their approval or a rule.`,
        input: null,
        raw: event.commit,
        tone: "plain",
      };
    case "branch_merged":
      return {
        title: `Merged ${event.from} into ${event.branch}`,
        detail: `A task's merge, made with the person's git. ${event.branch} was at ${event.old.slice(0, 12)} before.`,
        input: null,
        raw: event.commit,
        tone: "plain",
      };
    case "pull_request_reply_posted":
      return {
        title: `Replied on pull request #${event.number}`,
        detail: "An agent's reply to a comment, posted as you.",
        input: event.url,
        raw: event.comment,
        tone: "plain",
      };
    case "pull_request_merged":
      return {
        title: event.queued
          ? `Pull request #${event.number} set to merge when checks pass`
          : `Pull request #${event.number} merged`,
        detail: event.agreed
          ? `At ${event.head.slice(0, 12)}, as the project's merge agreement lets Ovra.`
          : `At ${event.head.slice(0, 12)}, on the person's Merge.`,
        input: event.url,
        raw: null,
        tone: "plain",
      };
    case "pull_request_opened":
      return {
        title: `Pull request #${event.number} opened`,
        detail: `From review ${event.review}, on ${event.remote}, by a person.`,
        input: event.url,
        raw: null,
        tone: "plain",
      };
    case "network_refused":
      return { title: `Network refused: ${event.host}`, detail: event.reason, input: null, raw: null, tone: "refused" };
    case "secret_used":
      return {
        title: `Secret ${event.name} used`,
        detail: `Sent to ${event.host}. The log never keeps its value.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "server_started":
      return {
        title: `Server ${event.name} started`,
        detail: `Run ${event.generation}, started ${event.by.kind === "person" ? "by a person" : `by agent ${event.by.session}`}.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "server_stopped":
      return {
        title: `Server ${event.name} stopped`,
        detail: `Run ${event.generation}, ${event.code === null ? "ended by a signal" : `exit code ${event.code}`}.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "loopback_granted":
      return {
        title: `Server reachable on localhost:${event.port}`,
        detail: `The agent may reach server ${event.server} (run ${event.generation}) while it runs.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "public_link_opened":
      return {
        title: `Public link to ${event.name} opened`,
        detail: `Anyone with ${event.url} could reach server ${event.name} (run ${event.generation}).`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "desktop_app_launched":
      return {
        title: `Ran ${event.name}`,
        detail: `As you, outside the sandbox, in ${event.cwd}.`,
        input: event.command.join(" "),
        raw: null,
        tone: "plain",
      };
    case "desktop_app_closed":
      return {
        title: `${event.name} closed`,
        detail: `${APP_CLOSED_BY[event.why] ?? event.why}.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "public_link_closed":
      return {
        title: `Public link to ${event.name} closed`,
        detail: `${event.url} closed (${CLOSED_BY[event.why] ?? event.why}).`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "loopback_revoked":
      return {
        title: `Server no longer reachable on localhost:${event.port}`,
        detail: `Server ${event.server} (run ${event.generation}) stopped, or the agent did.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "language_server_started":
      return {
        title: `Language server ${event.name} started`,
        detail:
          event.sandbox === null
            ? `For ${event.language} files, without a sandbox: it could read and change your files.`
            : `For ${event.language} files, in the sandbox (${event.sandbox}).`,
        input: null,
        raw: null,
        tone: event.sandbox === null ? "warn" : "plain",
      };
    case "language_server_stopped":
      return {
        title: `Language server ${event.name} ${event.reason === null ? "stopped" : "failed"}`,
        detail: event.reason ?? `It served ${event.language} files.`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "board_entry":
      return {
        title: `${authorName(event.author).replace(/^You$/, "A person")} ${BOARD_ENTRY[event.what]} on a task board`,
        detail: `Entry ${event.entry} of task ${event.task}.`,
        input: event.text,
        raw: null,
        tone: "plain",
      };
    case "browser_navigation": {
      const verb = event.allowed ? "allowed" : "refused";
      if (event.script)
        return {
          title: `Agent ${event.allowed ? "may run" : "may not run"} scripts on ${event.origin}`,
          detail: `You typed there; scripts were ${verb} ${NAVIGATION_BY[event.by]}.`,
          input: null,
          raw: null,
          tone: event.allowed ? "plain" : "refused",
        };
      return {
        title: `Browser ${event.allowed ? "may open" : "may not open"} ${event.origin}`,
        detail: `The agent's browser was ${verb} ${NAVIGATION_BY[event.by]}.`,
        input: null,
        raw: null,
        tone: event.allowed ? "plain" : "refused",
      };
    }
    case "coordinator_started_task":
      return {
        title: "The Coordinator started a task instead of answering",
        detail: `Why: ${event.reason}${/[.!?…]$/.test(event.reason) ? "" : "."}`,
        input: null,
        raw: null,
        tone: "plain",
      };
    case "check_ran":
      return {
        title: "The check ran",
        detail: "Before review, where the task works.",
        input: event.command,
        raw: null,
        tone: "plain",
      };
    case "extension_failed":
      return {
        title: `Extension ${event.name} failed${event.turned_off ? " and is off" : ""}`,
        detail: `${event.reason.charAt(0).toUpperCase()}${event.reason.slice(1)}.${event.turned_off ? " It failed five times in a row. Turn it on in Settings > Extras > Extensions." : ""}`,
        input: null,
        raw: null,
        tone: "warn",
      };
    case "person_command":
      return {
        title: "You ran a command",
        // Where it ran is the task's start entry: with or without a sandbox.
        detail: "With ! in the task's reply box, where the task works.",
        input: event.command,
        raw: null,
        tone: "plain",
      };
  }
}

const pad = (n: number) => String(n).padStart(2, "0");

const DAY = new Intl.DateTimeFormat("en-GB", { day: "numeric", month: "short" });

/** Local time for a list row: `14:35` today, `1 Dec 14:35` on another day, with the year when it is another year. */
export function shortWhen(atMs: number, nowMs: number = Date.now()): string {
  const d = new Date(atMs);
  const now = new Date(nowMs);
  const time = `${pad(d.getHours())}:${pad(d.getMinutes())}`;
  if (d.toDateString() === now.toDateString()) return time;
  const day = DAY.format(d);
  return d.getFullYear() === now.getFullYear() ? `${day} ${time}` : `${day} ${d.getFullYear()} ${time}`;
}

/** Local time as `YYYY-MM-DD HH:MM:SS`. */
export function when(atMs: number): string {
  const d = new Date(atMs);
  const day = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  return `${day} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}
