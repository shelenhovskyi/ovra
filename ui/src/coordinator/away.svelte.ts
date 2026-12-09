// "While you were away" for the whole window (round 13, 3A): a break is
// noticed wherever the person left Ovra, not only on the Coordinator page,
// and each project's away line stays while the page comes and goes.

import type { ProjectId, ReportItem } from "../lib/protocol";
import { awayWords } from "./waits";

/**
 * One project's away line: how long, from when, the tasks done, failed or ready meanwhile (each with its one line
 * of outcome), and the line it follows, where the person came back.
 */
export type Away = { words: string; from: number; done: ReportItem[]; after: number | null };

/** A break of ten minutes or more: from when the window was hidden to when it came back. */
export type Break = { from: number; words: string };

class AwayWatch {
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
    if (words) this.last = { from: this.#leftAt, words };
    this.#leftAt = null;
  }

  /** The break `project`'s page has not shown yet, taken now: it shows it once. */
  take(project: ProjectId): Break | null {
    const last = this.last;
    if (!last || this.#taken.has(`${project} ${last.from}`)) return null;
    this.#taken.add(`${project} ${last.from}`);
    return last;
  }

  /** Tests: as a fresh window. */
  reset(): void {
    this.last = null;
    this.#leftAt = null;
    this.#taken.clear();
    for (const key of Object.keys(this.byProject)) delete this.byProject[key];
  }
}

export const awayWatch = new AwayWatch();

if (typeof document !== "undefined")
  document.addEventListener("visibilitychange", () => awayWatch.visibility(document.hidden));
