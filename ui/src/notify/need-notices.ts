// What the system notifications say about what waits for the person: one per
// task, about the approvals and questions that hold it up (results and
// failures come from `agent-events.ts`). A task with one request says what it
// would do and offers Allow once and Deny; with more, how many wait. Pure.

import { boxText } from "../approvals/box";
import { KEY_TOOL, PUSH_TOOL } from "../approvals/describe";
import type { PermissionRequest, SessionId } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { manyLine, rowText } from "../needs/rows";

export type NeedNotice = {
  /** One per task: a newer notice of the task replaces its older one. */
  tag: string;
  lead: SessionId;
  body: string;
  /** The entries it is about: a new one among them is worth telling. */
  keys: string[];
  /** The one request Allow once and Deny answer; null when it offers no buttons. */
  ask: PermissionRequest | null;
  /** What a click opens. */
  first: Need;
};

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

/** The first line with words, hidden where it looks like a secret, then cut to `max`. */
function clip(text: string, max: number): string {
  const line = quiet(text.split("\n").find((l) => l.trim() !== "") ?? "");
  return line.length <= max ? line : `${line.slice(0, max - 1)}…`;
}

/**
 * Allow once and Deny only where the notification shows the whole request
 * as Ovra's card would: one line, short, nothing hidden. A key holds for the
 * whole task once allowed, and a push's scope does not fit a line: both are
 * answered in Ovra only.
 */
function answerable(need: Need): PermissionRequest | null {
  if (need.what !== "tool") return null;
  const { request } = need;
  if (request.tool === KEY_TOOL || request.tool === PUSH_TOOL) return null;
  const { code } = boxText({ kind: "tool", request });
  const whole = code.trim();
  if (whole === "" || whole.includes("\n") || whole.length > MAX_CODE || quiet(whole) !== whole) return null;
  return request;
}

/** What one entry says: a request names what it would do. */
function oneLine(need: Need): string {
  if (need.what === "tool") {
    const text = boxText({ kind: "tool", request: need.request });
    const code = clip(text.code, MAX_CODE);
    return code ? `${text.head}:\n${code}` : text.head;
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
