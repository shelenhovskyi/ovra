// "While you were away" for the whole window (round 13, 3A): a break is
// noticed wherever the person left Ovra, not only on the Coordinator page,
// and each project's away line stays while the page comes and goes.

import type { ProjectId, ReportItem } from "../lib/protocol";
import { awayWords } from "./waits";

/**
 * One project's away line: how long, from when to when, the tasks done, failed or ready meanwhile, and the line it
 * goes before, the first one written after the person left (none: at the end). What the Coordinator said meanwhile
 * follows it in place, in the order it came.
 */
export type Away = { words: string; from: number; to: number; done: ReportItem[]; before: number | null };

/** A break of ten minutes or more: from when the window was hidden to when it came back. */
export type Break = { from: number; to: number; words: string };

class AwayWatch {
  /**
   * When this window opened: the person was not in Ovra before it, and is from then on. Time spent on other pages
   * of the window is not a break: what the Coordinator said meanwhile waits in place, under "New".
   */
  openedAt = Date.now();
  /** The latest break, until a newer one. */
  last = $state<Break | null>(null);
  /** Each project's away line, once its page has drawn it. */
  readonly byProject = $state<Record<ProjectId, Away>>({});
  /** The breaks each project's page took already: `${project} ${from}`. */
  readonly #taken = new Set<string>();
  #leftAt: number | null = null;

  /** The window was hidden or shown again (`visibilitychange`), at `now`. */
  visibility(hidden: boolean, now = Date.now()): void {
    if (hidden) {
      this.#leftAt = now;
      return;
    }
    if (this.#leftAt === null) return;
    const words = awayWords(now - this.#leftAt);
    if (words) this.last = { from: this.#leftAt, to: now, words };
    this.#leftAt = null;
  }

  /** The break `project`'s page has not shown yet, taken now: it shows it once. */
  take(project: ProjectId): Break | null {
    const last = this.last;
    if (!last || this.#taken.has(`${project} ${last.from}`)) return null;
    this.#taken.add(`${project} ${last.from}`);
    return last;
  }

  /** Whether an away line already says that `lead`'s task failed, with why and its next step: no toast says it again. */
  saysFailed(lead: string): boolean {
    return Object.values(this.byProject).some((away) =>
      away.done.some((item) => item.session === lead && item.outcome.state === "failed"),
    );
  }

  /** Tests: as a fresh window. */
  reset(): void {
    this.openedAt = Date.now();
    this.last = null;
    this.#leftAt = null;
    this.#taken.clear();
    for (const key of Object.keys(this.byProject)) delete this.byProject[key];
  }
}

export const awayWatch = new AwayWatch();

if (typeof document !== "undefined")
  document.addEventListener("visibilitychange", () => awayWatch.visibility(document.hidden));
