// `#` in a message box names another task of the project (docs/specs/task-context.md,
// "Other tasks"): the menu lists the project's tasks, open, done and archived,
// newest first; the chosen one goes as a chip, and the core adds its title,
// state, last report and changed files to the message.

import type { SessionId, SessionInfo } from "../lib/protocol";
import { rank } from "../palette/fuzzy";
import type { SessionRole } from "./sessions.svelte";
import { statusLabel } from "./status";

/** The `#query` (or full-width `＃query`) the caret is in, at a word's start; null outside one. `@#` is GitHub's. */
export function taskQuery(text: string, caret: number): { start: number; query: string } | null {
  const found = /(^|\s)[#＃]([^\s#＃@＠]*)$/.exec(text.slice(0, caret));
  if (!found) return null;
  const query = found[2] ?? "";
  return { start: caret - query.length - 1, query };
}

/** One task the `#` menu offers: its lead's session, its title and where it stands. */
export type TaskRow = { task: SessionId; label: string; detail: string };

/**
 * The tasks of `sessions` (one project's) matching `query`, newest first:
 * leads and agents alone, not the parts of a task, and not `own` (the task
 * the box replies to). An archived one says so.
 */
export function taskRows(
  sessions: readonly SessionInfo[],
  roles: ReadonlyMap<SessionId, SessionRole>,
  archived: ReadonlySet<SessionId>,
  own: string,
  query: string,
  limit: number,
): TaskRow[] {
  const tasks = sessions
    .filter((s) => {
      const role = roles.get(s.id);
      return s.id !== own && !(role?.kind === "worker" && role.coordinator !== null);
    })
    .map((s, at) => ({ s, at }))
    .sort((a, b) => (b.s.started_ms ?? 0) - (a.s.started_ms ?? 0) || b.at - a.at)
    .map(
      ({ s }): TaskRow => ({
        task: s.id,
        label: s.title.trim() || "Untitled task",
        detail: archived.has(s.id) ? "Archived" : statusLabel(s.status),
      }),
    );
  return rank(tasks, (t) => t.label, query, limit).map((r) => r.item);
}

/** The longest pill name a task's title gives, in characters. */
const PILL_CHARS = 32;

/** A task's title as its pill in the sentence: cut short, whole in the tooltip. */
export function pillName(title: string): string {
  const chars = [...title];
  return chars.length > PILL_CHARS
    ? `${chars
        .slice(0, PILL_CHARS - 1)
        .join("")
        .trimEnd()}…`
    : title;
}
