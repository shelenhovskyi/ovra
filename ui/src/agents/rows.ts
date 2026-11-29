// The agents panel's task list: which rows come first, and what each row
// says (its title, tooltip, call to action, state and workers' progress).
// Read from the sessions and task boards, so it is tested without the panel.

import type { TaskBoards } from "../board/boards.svelte";
import { isStill, type StatusKind, statusKind } from "../kit/status";
import type { SessionId, SessionInfo } from "../lib/protocol";
import type { AgentSessions } from "./sessions.svelte";
import { isBusy, isEnded } from "./status";

export type Chip = { text: string; tone: "warn" | "ok" };

export type Section = { key: string; name: string; rows: SessionInfo[] };

/**
 * By rank: needs the person (failed tasks too), working, queued (under
 * Working, as on the phone), changes to review, the rest. The phone's Tasks has the same four.
 */
const SECTIONS: [string, string][] = [
  ["needs-you", "Needs you"],
  ["working", "Working"],
  ["working", "Working"],
  ["ready", "Ready for review"],
  ["done", "Done"],
];

/** The state word each section's heading already says for its rows. */
const SAID: Record<string, string> = { "needs-you": "Needs you", working: "Working", ready: "Done", done: "Done" };

export class TaskRows {
  constructor(
    private readonly sessions: AgentSessions,
    private readonly boards: TaskBoards,
  ) {}

  /**
   * The row's call to action, if the person is needed. A task says how many
   * of its workers' changes wait; its workers in `list` do not say it again.
   */
  chip(s: SessionInfo, list: readonly SessionInfo[]): Chip | null {
    if (s.status.state === "waiting_for_approval") return { text: "Approve", tone: "warn" };
    const role = this.sessions.roles.get(s.id);
    if (role?.kind === "coordinator" && this.boards.openForPerson(role.task).length > 0)
      return { text: "Answer", tone: "warn" };
    // A hint only: the row says so, and the person decides.
    if (s.stuck && s.status.state === "working") return { text: "Stuck?", tone: "warn" };
    if (isBusy(s.status)) return null;
    const inTask = this.sessions.waitingInTask(s.id);
    if (inTask > 0) return { text: inTask > 1 ? `Review ${inTask}` : "Review", tone: "ok" };
    const told =
      role?.kind === "worker" && list.some((t) => t.id === role.coordinator && this.chip(t, list)?.tone === "ok");
    return this.sessions.waitsForReview(s.id) && !told ? { text: "Review", tone: "ok" } : null;
  }

  /**
   * A row's title: a worker under its task by its own name and what it was
   * asked to do (its first line), a task or a session by its title.
   */
  title(s: SessionInfo): string {
    // A schedule's run by the schedule's name: its prompt is the same every run.
    if (s.schedule) return `Scheduled · ${s.schedule}`;
    const role = this.sessions.roles.get(s.id);
    // One agent in its own copy is the task itself: its name ("agent") says nothing.
    if (role?.kind === "worker" && role.coordinator === null) return this.sessions.name(s.id);
    if (role?.kind === "worker") return s.title ? `${role.name} · ${s.title}` : role.name;
    return s.title || this.sessions.name(s.id);
  }

  /** The row's tooltip: the whole title, and a worker's branch and kept folder. */
  tip(s: SessionInfo): string {
    if (s.schedule) return `Started by the schedule "${s.schedule}": ${s.title}`;
    const role = this.sessions.roles.get(s.id);
    if (role?.kind !== "worker") return this.sessions.name(s.id);
    const kept = role.kept ? `\nIts folder was kept: ${role.kept}` : "";
    return `${role.name}${s.title ? `: ${s.title}` : ""}\nBranch ${role.branch}${kept}`;
  }

  /** Tasks in the order "needs you" first; a task's workers stay under it, in their order. */
  ordered(list: readonly SessionInfo[]): SessionInfo[] {
    return this.ranked(list).flatMap((g) => g.group);
  }

  /**
   * The same order in sections, for Tasks (docs/specs/tasks-window.md):
   * Needs you, Working, Ready for review and Done; empty ones are left out.
   * No counts: the title bar's "N needs you" is the one count (docs/glossary.md).
   */
  sections(list: readonly SessionInfo[]): Section[] {
    const out: Section[] = [];
    for (const { group, rank } of this.ranked(list)) {
      const [key, name] = SECTIONS[rank] ?? ["done", "Done"];
      let section = out.at(-1);
      if (section?.key !== key) {
        section = { key, name, rows: [] };
        out.push(section);
      }
      section.rows.push(...group);
    }
    return out;
  }

  /**
   * The row's state line, or null where its section's heading or its pill
   * says it already ("Needs you" under Needs you, with Approve beside it).
   */
  state(s: SessionInfo, section: string): string | null {
    // The core would not remove its copy: that is what the person needs to know.
    const role = this.sessions.roles.get(s.id);
    if (role?.kind === "worker" && role.kept && isEnded(s.status)) return "Folder kept";
    const label = this.sessions.status(s.id);
    return label === SAID[section] ? null : label;
  }

  private ranked(list: readonly SessionInfo[]): { group: SessionInfo[]; rank: number }[] {
    const groups: SessionInfo[][] = [];
    for (const s of list) {
      const role = this.sessions.roles.get(s.id);
      const last = groups.at(-1);
      if (role?.kind === "worker" && last?.[0]?.id === role.coordinator) last.push(s);
      else groups.push([s]);
    }
    return groups
      .map((group, at) => ({ group, at, rank: Math.min(...group.map((s) => this.rank(s, list))) }))
      .sort((a, b) => a.rank - b.rank || a.at - b.at);
  }

  /** How many of a task's workers are done (or wait for review), of how many; null without workers. */
  progress(coordinator: SessionId): { done: number; total: number } | null {
    const workers = this.sessions.workers(coordinator);
    const total = workers.length + (this.sessions.failedStarts.get(coordinator)?.length ?? 0);
    if (total === 0) return null;
    const done = workers.filter((w) => this.sessions.waitsForReview(w) || this.sessions.status(w) === "Done").length;
    return { done, total };
  }

  /**
   * The row's status glyph, one of the five the person sees: what the chip
   * asks for wins (an approval or a question is "needs you", changes to look
   * at are "ready"); a hint that it may be stuck leaves it working. A task
   * shows what its workers do while one waits for the person or works, even
   * when it is idle itself; "ready" only once none of them does.
   */
  glyph(s: SessionInfo, list: readonly SessionInfo[]): { kind: StatusKind; still: boolean } {
    if (this.tone(s) === "failed") return { kind: "failed", still: false };
    const chip = this.chip(s, list);
    const stuckHint = s.stuck && s.status.state === "working";
    if (chip?.tone === "warn" && !stuckHint) return { kind: "needs-you", still: false };
    if (this.sessions.roles.get(s.id)?.kind === "coordinator") {
      const ids = this.sessions.workers(s.id);
      const theirs = list.filter((w) => ids.includes(w.id)).map((w) => this.glyph(w, list));
      const busy =
        theirs.find((g) => g.kind === "needs-you") ??
        theirs.find((g) => g.kind === "working" && !g.still) ??
        theirs.find((g) => g.kind === "working");
      if (busy) return busy;
    }
    if (chip?.tone === "ok") return { kind: "ready", still: false };
    return { kind: statusKind(s.status), still: isStill(s.status) };
  }

  /** The row's colour: its state, except that failed and done follow what the row says. */
  tone(s: SessionInfo): string {
    const label = this.sessions.status(s.id);
    if (s.status.state === "failed" || label.startsWith("Failed")) return "failed";
    // A worker stopped with its task after it finished is done.
    if (label === "Done") return "idle";
    return s.status.state;
  }

  /**
   * Needs the person first (a failed task too: someone has to read why), then
   * working, then queued, then changes to review, then the rest.
   */
  private rank(s: SessionInfo, list: readonly SessionInfo[]): number {
    const chip = this.chip(s, list);
    if (chip?.tone === "warn" || this.tone(s) === "failed") return 0;
    if (isBusy(s.status)) return 1;
    if (s.status.state === "queued") return 2;
    return chip ? 3 : 4;
  }
}
