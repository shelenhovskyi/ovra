// What the menu-bar icon and the Dock badge show (`app/src/outside.rs`):
// one row per task, as the Needs you list has them (ADR 0022), then the
// tasks at work with how long they have run. A task with one approval
// carries what it asks, so the icon's menu can answer it. Pure.

import type { SessionRole } from "../agents/sessions.svelte";
import { span } from "../kit/time";
import type { ProjectId, SessionId, SessionInfo } from "../lib/protocol";
import type { Attention, AttentionQuestion, AttentionTask } from "../lib/transport";
import type { Need } from "../needs/queue";
import { askLine, manyLine, rowText } from "../needs/rows";

/** States in which an agent counts as working; a queued one has not begun. */
const WORKING = new Set<SessionInfo["status"]["state"]>(["preparing", "starting", "working"]);

/** The key of a working task's row; picking it opens the task. */
export function workingKey(lead: SessionId): string {
  return `working:${lead}`;
}

export type AttentionSource = {
  needs: readonly Need[];
  sessions: readonly SessionInfo[];
  /** Sessions the person closed: not shown. */
  hidden: ReadonlySet<SessionId>;
  roles: ReadonlyMap<SessionId, SessionRole>;
  /** The name a row's project is shown under; "" while one project is open. */
  projectName: (id: ProjectId | undefined) => string;
  /**
   * Why an approval must be read in the window first, as its Needs you row says
   * beside Allow ("No sandbox", "Runs outside the project"); "" when nothing does.
   * The menu offers no Allow for such a request: it would hide that.
   */
  warning: (need: Need) => string;
  now: number;
  /** The open projects, and the one the window shows, for the panel's box. */
  projects?: { id: ProjectId; name: string }[];
  current?: ProjectId | "";
};

/**
 * A question the panel answers with one press, as Needs you does: one with options or a Done, and no settings to
 * look over. Its answers are the words sent.
 */
export function questionOf(need: Need): AttentionQuestion | null {
  if (need.what !== "question" || need.task === null) return null;
  const body = need.entry.body;
  if (body.kind !== "question" || body.settings?.length) return null;
  const options = body.options?.length ? [...body.options] : [];
  if (!options.length && body.done) {
    if (body.fallback) options.push(body.fallback);
    options.push(body.done);
  }
  if (!options.length) return null;
  const recommended = body.options?.length ? (body.recommended ?? null) : options.length - 1;
  return { text: body.text, options, recommended };
}

export function attentionOf(
  source: AttentionSource,
  shown: { icon: boolean; badge: boolean; dark: boolean },
): Attention {
  const byId = new Map(source.sessions.map((s) => [s.id, s]));
  const title = (lead: SessionId) => byId.get(lead)?.title.trim() || "Untitled task";
  const kind = (lead: SessionId) => byId.get(lead)?.kind ?? null;
  const project = (lead: SessionId) => source.projectName(byId.get(lead)?.project);

  const groups = new Map<SessionId, Need[]>();
  for (const need of source.needs) groups.set(need.lead, [...(groups.get(need.lead) ?? []), need]);
  const tasks: AttentionTask[] = [];
  for (const [lead, all] of groups) {
    const [first] = all as [Need, ...Need[]];
    const asks = all.length === 1 && (first.what === "tool" || first.what === "site") && !source.warning(first);
    const ask = asks ? askLine(first) : null;
    tasks.push({
      key: first.key,
      project: project(lead),
      title: title(lead),
      // The menu has no Failed mark beside the line, so the line says it.
      line:
        all.length > 1
          ? manyLine(all)
          : (ask?.line ?? (first.kind === "failed" ? `Failed: ${rowText(first).line}` : rowText(first).line)),
      state: first.kind === "review" ? "review" : "needs",
      // The request spelled out, when the row's words do not already say it.
      ask: ask ? (ask.whole && ask.whole !== ask.line ? ask.whole : ask.line) : null,
      kind: kind(lead),
      question: all.length === 1 ? questionOf(first) : null,
    });
  }

  // A part at work is its task's: the task's row says since when the first of them works.
  const coordinators = new Map<string, SessionId>();
  for (const [id, role] of source.roles) if (role.kind === "coordinator") coordinators.set(role.task, id);
  const since = new Map<SessionId, number | null>();
  for (const s of source.sessions) {
    if (source.hidden.has(s.id) || !WORKING.has(s.status.state)) continue;
    const role = source.roles.get(s.id);
    const lead = (role?.kind === "worker" && coordinators.get(role.task)) || s.id;
    if (groups.has(lead) || source.hidden.has(lead)) continue;
    const at = s.status_since_ms ?? null;
    const was = since.get(lead);
    since.set(lead, was === undefined ? at : was === null || at === null ? (was ?? at) : Math.min(was, at));
  }
  for (const [lead, at] of since)
    tasks.push({
      key: workingKey(lead),
      project: project(lead),
      title: title(lead),
      line: at === null ? "" : span(Math.max(0, source.now - at)),
      state: "working",
      ask: null,
      kind: kind(lead),
      question: null,
    });

  return {
    icon: shown.icon,
    badge: shown.badge,
    dark: shown.dark,
    tasks,
    projects: source.projects ?? [],
    current: source.current ?? "",
  };
}
