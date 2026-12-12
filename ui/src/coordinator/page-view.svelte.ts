// What the Coordinator page (Page.svelte) shows, worked out from the conversation's lines and what waits,
// without the DOM: where each task's ask and each question stand, what was settled or decided by which
// line, which task lines hang under the Coordinator's words, and which lines are drawn while a long
// conversation opens or the person scrolls up. The page keeps the stores, scroll, focus and observers;
// this model is tested on its own (docs/roadmap-next.md).

import { SvelteMap, SvelteSet } from "svelte/reactivity";
import type { NamedTask } from "../agents/task-links";
import type { CoordinatorEntry, SessionId } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { forYouRuns } from "./for-you";
import type { Answered, Decided } from "./questions";
import { footnotes, namedFeet, shownReports, startedAbove, withoutAway } from "./report";
import type { Said, Wait } from "./waits";

/** What the model reads from the page, each time it is asked. */
export type PageInput = {
  /** The open project's id; another one starts the drawing over. */
  project: string | null;
  /** The lines shown: since the person started over, or all of them once they asked. */
  entries: CoordinatorEntry[];
  /** Each task's ask that waits, one per task. */
  waiting: Wait[];
  /** The project's open board questions for the person. */
  asked: Need[];
  /** What Ovra decided after 30 minutes, and what the person decided here a moment ago. */
  decided: Decided[];
  answered: Answered[];
  /** The line "New" goes above, the line a break began at and a line asked for: each must be drawn. */
  newAt: number | null;
  awayBefore: number | null;
  asking: number | null;
  /** What a "While you were away" block sums up (`awayWatch`), said once there. */
  away: Parameters<typeof withoutAway>[2];
  /** The project's tasks by title: a title in an answer links to its task. */
  named: Map<string, NamedTask>;
  /** The task titles an answer names. */
  titles: (text: string) => string[];
};

type Row = { lead: string; wait: Wait | null };

/**
 * A long conversation opens with its last `SOON` lines, about a screen, and draws up to its last
 * `FIRST` a few at a time after each frame; older lines come `MORE` at a time.
 */
const SOON = 15;
export const FIRST = 60;
export const MORE = 60;

/** The line in `entries` that was last at `ms`; 0 before them all. */
export function lineAt(entries: readonly CoordinatorEntry[], ms: number): number {
  let id = 0;
  for (const entry of entries) {
    if (entry.at_ms > ms) break;
    id = entry.id;
  }
  return id;
}

/**
 * The Started lines in a row hang under what the Coordinator said just
 * before them; a run that follows no words of its own stands apart, as a
 * line of its own: its first line's id. No fixed sentence leads it: the task's
 * line says it (owner, 2026-12-07: Ovra's own sentences are not in the person's language).
 */
export function apartRuns(entries: readonly CoordinatorEntry[]): Set<number> {
  const out = new Set<number>();
  let first: CoordinatorEntry | undefined;
  let before: CoordinatorEntry | undefined;
  const close = () => {
    if (first && before?.kind !== "reply") out.add(first.id);
    first = undefined;
  };
  for (const entry of entries) {
    if (entry.kind === "started") {
      first ??= entry;
      continue;
    }
    close();
    before = entry;
  }
  close();
  return out;
}

/** A task hung under the person's bubble it answers: started for it, passed its words, or continued. */
export type Hook = { session: SessionId; verb: "Started" | "Passed on to" | "Continued" };

/**
 * The tasks each of the person's lines went to, by the line's id, from the Started, Passed on and
 * Continued lines that answer it, and those lines (`hooked`): the tasks hang under the person's bubble
 * as hooks, so a hand-off reads as one line, not three (docs/specs/chat-style-a.md, 1). Only lines
 * drawn count; a task named twice hangs once; a Continued line with a task that could not go on stays
 * a line of its own, as its reason needs words.
 */
export function hooksUnder(entries: readonly CoordinatorEntry[]): { hooks: Map<number, Hook[]>; hooked: Set<number> } {
  const hooks = new Map<number, Hook[]>();
  const hooked = new Set<number>();
  const yours = new Set(entries.flatMap((e) => (e.kind === "you" ? [e.id] : [])));
  const hang = (entry: number, reply_to: number, verb: Hook["verb"], sessions: readonly SessionId[]) => {
    if (!yours.has(reply_to)) return;
    const under = hooks.get(reply_to) ?? [];
    for (const session of sessions) if (!under.some((h) => h.session === session)) under.push({ session, verb });
    hooks.set(reply_to, under);
    hooked.add(entry);
  };
  for (const e of entries) {
    if (e.kind === "started") hang(e.id, e.reply_to, "Started", [e.session]);
    else if (e.kind === "forwarded") hang(e.id, e.reply_to, "Passed on to", [e.session]);
    else if (e.kind === "resumed" && !e.not_resumed?.length) hang(e.id, e.reply_to, "Continued", e.sessions ?? []);
  }
  return { hooks, hooked };
}

export class PageModel {
  readonly #in: () => PageInput;

  constructor(input: () => PageInput) {
    this.#in = input;
  }

  get #props(): PageInput {
    return this.#in();
  }

  get #entries() {
    return this.#props.entries;
  }

  /** What answers given in the rows did, by task, until the page goes; a task that waits again drops it. */
  readonly answered = new SvelteMap<string, Said & { key: string; after: number }>();
  /** Rows the person opened: kept while an answer given in them goes through. */
  readonly opened = new SvelteSet<string>();
  /** Where each row first showed: a row that settles stays in its place, so nothing moves under the pointer. */
  readonly #firstAt = new Map<string, number>();
  /**
   * Where each task's ask first showed: the line that was last when it began to wait. A row stays there, so nothing
   * moves under the pointer and the person's later lines go under it (owner, 2026-12-09, variant A).
   */
  readonly anchorAt = new Map<string, number>();

  /** Another project: what this page remembered of the one before goes. */
  reset(): void {
    this.answered.clear();
    this.opened.clear();
    this.#firstAt.clear();
    this.anchorAt.clear();
  }

  /** A task that waits again, for something else, drops what an answer in its row did. */
  dropStale(): void {
    for (const wait of this.#props.waiting) {
      const was = this.answered.get(wait.need.lead);
      if (was && was.key !== wait.need.key) this.answered.delete(wait.need.lead);
    }
  }

  /** A row per task that waits, was answered here or is open, in the order each first showed. */
  readonly rows = $derived.by((): Row[] => {
    const by = new Map(this.#props.waiting.map((w) => [w.need.lead, w]));
    const leads = [...new Set([...by.keys(), ...this.answered.keys(), ...this.opened])];
    for (const lead of leads) if (!this.#firstAt.has(lead)) this.#firstAt.set(lead, this.#firstAt.size);
    leads.sort((a, b) => (this.#firstAt.get(a) ?? 0) - (this.#firstAt.get(b) ?? 0));
    return leads.map((lead) => ({ lead, wait: by.get(lead) ?? null }));
  });

  /** Rows an answer given here settled: each a quiet line after the line that was last then. */
  isSettled(row: Row): boolean {
    return row.wait === null && this.answered.has(row.lead);
  }

  /** The line something that began to wait at `since` goes after; the last line when nobody knows. */
  #anchorOf(since: number | null): number {
    return since === null ? (this.#entries.at(-1)?.id ?? 0) : lineAt(this.#entries, since);
  }

  /** What waits, by the line it goes after: each task's ask and the questions asked then. */
  readonly placed = $derived.by(() => {
    const out = new Map<number, { rows: Row[]; asked: Need[] }>();
    const at = (id: number) => {
      const here = out.get(id) ?? { rows: [], asked: [] };
      out.set(id, here);
      return here;
    };
    for (const row of this.rows) {
      if (this.isSettled(row)) continue;
      let anchor = this.anchorAt.get(row.lead);
      if (anchor === undefined) {
        anchor = this.#anchorOf(row.wait?.need.since ?? null);
        this.anchorAt.set(row.lead, anchor);
      }
      at(anchor).rows.push(row);
    }
    // A task's questions are one card, where its first one was asked: never split by a line that came between them.
    const { asked } = this.#props;
    const first = new Map<string, number | null>();
    for (const need of asked) {
      const was = first.get(need.lead);
      first.set(
        need.lead,
        was === undefined ? need.since : was === null || need.since === null ? null : Math.min(was, need.since),
      );
    }
    for (const need of asked) at(this.#anchorOf(first.get(need.lead) ?? null)).asked.push(need);
    return out;
  });

  /** What the person or Ovra decided, by the line it follows: said where it happened, not gathered at the end. */
  readonly quiet = $derived.by(() => {
    const entries = this.#entries;
    const out = new Map<number, { settled: SessionId[]; decided: Decided[]; answered: Answered[] }>();
    const at = (id: number) => {
      const here = out.get(id) ?? { settled: [], decided: [], answered: [] };
      out.set(id, here);
      return here;
    };
    const from = entries[0]?.at_ms ?? 0;
    for (const row of this.rows)
      if (this.isSettled(row)) at(this.answered.get(row.lead)?.after ?? 0).settled.push(row.lead as SessionId);
    for (const row of this.#props.decided) if (row.at >= from) at(lineAt(entries, row.at)).decided.push(row);
    // An answer stands where its question was asked, never at the end, away from it (owner, 2026-12-10).
    for (const row of this.#props.answered)
      if (row.at >= from) at(lineAt(entries, row.question.at_ms ?? row.at)).answered.push(row);
    return out;
  });

  /** The reports whose tasks hang under the Coordinator's words after them, by the reply's id (owner, 2026-12-09). */
  readonly feet = $derived(footnotes(this.#entries, shownReports(this.#entries, true)));
  readonly footed = $derived(new Set([...this.feet.values()].flat()));
  /** One row per task across the reports, in the latest that names it; what needs the person is in the rows of what waits. */
  readonly #reports = $derived(shownReports(this.#entries, this.footed));
  /** The report rows the away block sums up are said once, there (round 13, 3A). */
  readonly reportRows = $derived(withoutAway(this.#reports, this.#entries, this.#props.away));
  /** Tasks whose Started line is right above a report: there it adds only what they did, not their title again. */
  readonly beside = $derived(startedAbove(this.#entries));
  /** Started lines that follow no words of the Coordinator's own: each run stands apart. */
  readonly apart = $derived(apartRuns(this.#entries));

  /** Tasks a reply names that no line under it shows yet: a line each, opening its latest report (owner, 2026-12-10). */
  readonly namedUnder = $derived.by(() => {
    const { named, titles } = this.#props;
    const entries = this.#entries;
    return namedFeet(entries, new Map([...named].map(([title, task]) => [title, task.id])), titles, (reply) => {
      const shown = new Set<string>();
      const said = entries.find((e) => e.id === reply);
      if (said?.kind === "reply") for (const hook of this.hooks.get(said.reply_to) ?? []) shown.add(hook.session);
      for (const id of this.feet.get(reply) ?? []) {
        for (const item of this.reportRows.get(id) ?? []) shown.add(item.session);
        const under = entries.find((e) => e.id === id);
        if (under?.kind === "report") for (const s of under.working ?? []) shown.add(s);
      }
      return shown;
    });
  });

  /** The tasks whose lines stand under line `id` (its Started line, its report, or the reports hung under its words). */
  linedAt(id: number): Set<string> {
    const out = new Set<string>();
    const line = this.#entries.find((e) => e.id === id);
    if (line?.kind === "started") out.add(line.session);
    for (const report of [id, ...(this.feet.get(id) ?? [])])
      for (const item of this.reportRows.get(report) ?? []) out.add(item.session);
    return out;
  }

  /** When a task's latest report was, to open its conversation there. */
  lastReport(session: string): number | undefined {
    const entries = this.#entries;
    for (let n = entries.length - 1; n >= 0; n--) {
      const e = entries[n];
      if (e?.kind === "report" && e.items.some((i) => i.session === session)) return e.at_ms;
    }
    return undefined;
  }

  /** The first line drawn in `project`'s conversation, by id, once its first frame is on screen: new lines join below. */
  #drawFrom = $state.raw<{ project: string | null; id: number }>({ project: null, id: 0 });

  /** Whether this project's conversation started drawing. */
  get drawing(): boolean {
    return this.#drawFrom.project === this.#props.project;
  }

  /** The lowest line that must be drawn: the "New" line's, the break's, or one asked for. */
  readonly #needed = $derived.by(() => {
    const { newAt, awayBefore, asking } = this.#props;
    let low = Number.POSITIVE_INFINITY;
    for (const id of [newAt, awayBefore, asking]) if (id !== null) low = Math.min(low, id);
    return low;
  });

  /** Where in `entries` the drawn lines start. */
  readonly fromAt = $derived.by(() => {
    const entries = this.#entries;
    const set = this.drawing ? this.#drawFrom.id : null;
    let at = set === null ? Math.max(0, entries.length - SOON) : entries.findIndex((e) => e.id >= set);
    if (at < 0) at = entries.length;
    if (this.#needed !== Number.POSITIVE_INFINITY) {
      const need = entries.findIndex((e) => e.id >= this.#needed);
      if (need >= 0) at = Math.min(at, need);
    }
    return at;
  });

  readonly drawnEntries = $derived(this.fromAt > 0 ? this.#entries.slice(this.fromAt) : this.#entries);

  /** The tasks hung under each drawn line of the person's, and the lines they replace in the stream. */
  readonly #hung = $derived(hooksUnder(this.drawnEntries));
  readonly hooks = $derived(this.#hung.hooks);
  readonly hooked = $derived(this.#hung.hooked);
  /** Lines answered for the person that follow each other: one block for a run. */
  readonly forYou = $derived(forYouRuns(this.drawnEntries));

  /** What waits after a line not drawn: first among the drawn lines, as it is above them all. */
  readonly waitsAbove = $derived.by(() => {
    const first = this.drawnEntries[0]?.id;
    if (this.fromAt === 0 || first === undefined) return [0];
    return [...this.placed.keys()].filter((id) => id < first).sort((a, b) => a - b);
  });

  /**
   * Draws lines from `entries[at]` on. What the person reads stays where it was by itself: the body's
   * scroll position counts from its end (kit/end-box.ts), and nothing below it changed.
   */
  drawFromAt(at: number): void {
    this.#drawFrom = { project: this.#props.project, id: this.#entries[Math.max(0, at)]?.id ?? 0 };
  }

  /** Draws from line `id` on (the lines before a start over, all of them for find). */
  drawFromLine(id: number): void {
    this.#drawFrom = { project: this.#props.project, id };
  }

  /** Draws `MORE` older lines above. */
  showEarlier(): void {
    if (this.fromAt > 0) this.drawFromAt(this.fromAt - MORE);
  }

  /** Draws `SOON` more of the first `FIRST` lines of `project`; false once there are no more. */
  drawMore(project: string | null): boolean {
    const length = this.#entries.length;
    if (this.#drawFrom.project !== project || this.fromAt === 0 || length - this.fromAt >= FIRST) return false;
    this.drawFromAt(Math.max(this.fromAt - SOON, length - FIRST));
    return true;
  }
}
