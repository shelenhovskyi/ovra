// What the system notifications say about what waits for the person: one per
// task, about the approvals and questions that hold it up (results and
// failures come from `agent-events.ts`). A task with one request says what it
// would do and offers its Allow and Deny; one question offers its options and
// a Reply field; with more, how many wait. Pure, but for the site ids.

import { allowLabel, boxText } from "../approvals/box";
import { KEY_TOOL, RUN_BUILD_TOOL, USE_SIMULATOR_TOOL } from "../approvals/describe";
import type { NavigationAsk } from "../browser/browser.svelte";
import type { BoardEntry, PermissionRequest, SessionId, TaskId } from "../lib/protocol";
import type { NoticeButton } from "../lib/transport";
import type { Need } from "../needs/queue";
import { manyLine, rowText } from "../needs/rows";

export type NeedNotice = {
  /** One per task: a newer notice of the task replaces its older one. */
  tag: string;
  lead: SessionId;
  body: string;
  /** The entries it is about: a new one among them is worth telling. */
  keys: string[];
  /** The one request or question its buttons answer; null when it offers none. */
  ask: NoticeAnswers | null;
  /** What a click opens. */
  first: Need;
};

/** What a notification's buttons and Reply field answer, and how; a request's or site's are Allow then Deny, or Deny alone. */
export type NoticeAnswers = {
  id: string;
  buttons: NoticeButton[];
  reply: boolean;
} & (
  | { what: "tool"; request: PermissionRequest }
  | { what: "site"; site: NavigationAsk }
  /** Each button answers with its whole option (its label may be cut); Reply with the words typed. */
  | { what: "question"; task: TaskId; entry: BoardEntry; options: string[] }
);

const DENY: NoticeButton = { label: "Deny", destructive: true };
/** A question's options the notification offers as buttons: macOS shows about four. */
const MAX_OPTIONS = 4;
/** The longest button label the app shows whole (`MAX_LABEL` in `app/src/notices.rs`). */
const MAX_LABEL = 40;

/** How much of the thing itself a notification shows. */
const MAX_CODE = 120;

/** The notice's tag for a task. */
function noticeTag(lead: SessionId): string {
  return `needs:${lead}`;
}

/**
 * Hides what looks like a secret: `TOKEN=…`, `--password …`, a bearer
 * token, a password in a URL, a long run of key-like characters. A notification shows on the
 * screen, in Notification Center and maybe on the lock screen.
 */
export function quiet(text: string): string {
  return text
    .replace(/\/\/[^/\s:@]+:[^@\s]+@/g, "//•••@")
    .replace(/\b(bearer|basic)\s+[A-Za-z0-9._~+/=-]+/gi, "$1 •••")
    .replace(
      /\b([A-Za-z0-9_]*(?:token|secret|passw(?:or)?d|pass|api[_-]?key|auth|credential)[A-Za-z0-9_]*)(\s*[=:]\s*|\s+)("[^"]*"|'[^']*'|\S+)/gi,
      "$1$2•••",
    )
    .replace(/[A-Za-z0-9+/_=-]{32,}/g, "•••");
}

/**
 * The first line with words, hidden where it looks like a secret, then cut
 * to `max`; "…" says that more follows, in the line or after it.
 */
function clip(text: string, max: number): string {
  const lines = text.split("\n");
  const at = lines.findIndex((l) => l.trim() !== "");
  const line = quiet(lines[at] ?? "");
  const more = lines.slice(at + 1).some((l) => l.trim() !== "");
  if (line.length > max) return `${line.slice(0, max - 1)}…`;
  return more ? `${line} …` : line;
}

/**
 * Each site ask's id for the system's identifier: short (an origin may be
 * long), never another ask's, the same each time the notices are worked out.
 * The one state this file keeps.
 */
const siteIds = new Map<string, string>();

function siteId(key: string): string {
  let id = siteIds.get(key);
  if (id === undefined) {
    id = `site-${siteIds.size + 1}`;
    siteIds.set(key, id);
  }
  return id;
}

/**
 * Ovra's own asks: their first line says it all, and what follows is Ovra's
 * own "What happens", which a notification may leave out.
 */
const OWN_ASKS = new Set([KEY_TOOL, USE_SIMULATOR_TOOL, RUN_BUILD_TOOL]);

/** What the notification shows of a request: all its lines, or the first of Ovra's own asks. */
function shownCode(request: PermissionRequest): string {
  const code = boxText({ kind: "tool", request }).code.trim();
  const own = OWN_ASKS.has(request.tool) && request.call?.command === undefined;
  return own ? (code.split("\n")[0] ?? "") : code;
}

/**
 * Whether the notification shows what Allow would let through: one line,
 * not cut, nothing hidden as a secret. A command on several lines, a file's
 * content or diff, a push's files and warning, a task's prompt or a tool's
 * input are not shown: those are allowed in Ovra.
 */
function shownWhole(request: PermissionRequest): boolean {
  return plain(shownCode(request));
}

/** One line, not cut, nothing hidden as a secret, no invisible or direction-turning characters. */
function plain(text: string): boolean {
  return text !== "" && text.length <= MAX_CODE && quiet(text) === text && !/[\p{Cc}\p{Cf}]/u.test(text);
}

/**
 * What the buttons answer: every request and site with Deny, and its own
 * Allow (as its card says it: Allow once, Allow for this task) where the
 * notification shows what it would let through (a command cut or on several
 * lines, a cut site, is allowed in Ovra); a question with its options or its
 * Done, and a Reply field. A question with settings to look over is
 * answered in Ovra. Secrets stay hidden: what they stand for is not read to decide.
 */
function answerable(need: Need): NoticeAnswers | null {
  if (need.what === "tool") {
    const { request } = need;
    const allow = { label: allowLabel({ kind: "tool", request }) };
    const buttons = shownWhole(request) ? [allow, DENY] : [DENY];
    return { id: request.id, buttons, reply: false, what: "tool", request };
  }
  if (need.what === "site") {
    const allow = { label: allowLabel({ kind: "site", ask: need.ask }) };
    // A script where the person typed is allowed in Ovra, whose card says what it could read.
    const buttons = !need.ask.script && plain(need.ask.origin) ? [allow, DENY] : [DENY];
    return { id: siteId(need.key), buttons, reply: false, what: "site", site: need.ask };
  }
  if (need.what !== "question" || need.task === null) return null;
  const body = need.entry.body;
  if (body.kind !== "question" || body.settings?.length) return null;
  const labels = body.done ? [body.fallback, body.done] : (body.options ?? []);
  // Never one that would show empty: the buttons are named by their place.
  const options = labels.filter((l): l is string => l !== undefined && l.replace(/\p{Cc}/gu, "").trim() !== "");
  // Buttons the person can tell apart, each the whole option it answers with.
  const fits = options.every((o) => o.length <= MAX_LABEL) && new Set(options).size === options.length;
  const shown = options.length <= MAX_OPTIONS && fits ? options : [];
  const buttons = shown.map((label) => ({ label }));
  return {
    id: need.entry.id,
    buttons,
    reply: true,
    what: "question",
    task: need.task,
    entry: need.entry,
    options: shown,
  };
}

/** What one entry says: a request names what it would do. */
function oneLine(need: Need): string {
  if (need.what === "tool") {
    const text = boxText({ kind: "tool", request: need.request });
    const code = clip(shownCode(need.request), MAX_CODE);
    const said = code || clip(text.plain, MAX_CODE);
    return said ? `${text.head}:\n${said}` : text.head;
  }
  return clip(rowText(need).line, MAX_CODE * 2);
}

/** One notice per task that an approval or a question holds up, in the list's order. */
export function needNotices(list: readonly Need[]): NeedNotice[] {
  const byLead = new Map<SessionId, Need[]>();
  for (const need of list) {
    if (need.kind !== "approval" && need.kind !== "question") continue;
    const all = byLead.get(need.lead);
    if (all) all.push(need);
    else byLead.set(need.lead, [need]);
  }
  return [...byLead].map(([lead, all]) => {
    const first = all[0] as Need;
    const alone = all.length === 1;
    const ask = alone ? answerable(first) : null;
    return {
      tag: noticeTag(lead),
      lead,
      body: alone ? oneLine(first) : `${manyLine(all)} wait for you`,
      keys: all.map((n) => n.key),
      ask,
      first,
    };
  });
}
