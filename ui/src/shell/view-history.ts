// Go back and Go forward between the window's places, as in a browser: the
// Coordinator or a task in the centre (or Earlier tasks, a small view), and
// the side's tab. `ViewHistory` keeps the places; `Swipe` reads a two-finger
// trackpad swipe (or a mouse's sideways wheel) out of wheel events.

import type { ProjectId } from "../lib/protocol";
import type { Selected, SheetTarget, SideTab } from "./workspace.svelte";

/** One place of the window. */
export type View = {
  project: ProjectId;
  selected: Selected;
  /** Earlier tasks or a small view in the centre, over the selection. */
  sheet: SheetTarget | null;
  /** The side's tab while it is open. */
  side: { tab: SideTab; scope: "task" | "project" } | null;
};

export type Direction = "back" | "forward";

/** Places kept per window; the oldest go first. */
const HISTORY_MAX = 50;

const sameView = (a: View, b: View) => JSON.stringify(a) === JSON.stringify(b);

export class ViewHistory {
  #views: View[] = [];
  #index = -1;

  constructor(readonly max = HISTORY_MAX) {}

  get current(): View | null {
    return this.#views[this.#index] ?? null;
  }

  /** The window shows `view`: a new place, unless it is the current one. Places ahead are dropped. */
  visit(view: View): void {
    const current = this.current;
    if (current && sameView(current, view)) return;
    this.#views.splice(this.#index + 1, Infinity, view);
    if (this.#views.length > this.max) this.#views.shift();
    this.#index = this.#views.length - 1;
  }

  /** The window settled on `view` after going back or forward: it is what the current place is now. */
  replace(view: View): void {
    if (this.#index < 0) this.visit(view);
    else this.#views[this.#index] = view;
  }

  /** Whether a place that `shows` can show lies that way. */
  can(direction: Direction, shows: (view: View) => boolean = () => true): boolean {
    return this.#find(direction, shows) !== null;
  }

  /** Moves to the next place that way that `shows` can show (a task archived since is passed over). */
  go(direction: Direction, shows: (view: View) => boolean = () => true): View | null {
    const index = this.#find(direction, shows);
    if (index === null) return null;
    this.#index = index;
    return this.#views[index] ?? null;
  }

  #find(direction: Direction, shows: (view: View) => boolean): number | null {
    const step = direction === "back" ? -1 : 1;
    for (let i = this.#index + step; i >= 0 && i < this.#views.length; i += step) {
      const view = this.#views[i];
      if (view && shows(view)) return i;
    }
    return null;
  }
}

/** How far fingers travel sideways, in pixels, before a swipe goes back or forward. */
export const SWIPE_DISTANCE = 140;
/** A pause longer than this between wheel events ends a gesture. */
const GESTURE_GAP_MS = 220;
/** Movement that decides whether a gesture is sideways or up and down. */
const DECIDE_DISTANCE = 10;

type WheelLike = Pick<WheelEvent, "deltaX" | "deltaY" | "deltaMode" | "ctrlKey" | "shiftKey" | "timeStamp"> & {
  /** WebKit only: true when the system scrolls the "natural" way (the content follows the fingers). */
  webkitDirectionInvertedFromDevice?: boolean;
};

/**
 * One gesture at a time, from wheel events: sideways from its start, it goes
 * back when the fingers move right (as in Safari) and forward when they move
 * left. A gesture that starts up or down, a pinch, Shift with a wheel and a
 * gesture over something that scrolls sideways that way stay scrolls. The
 * momentum after a swipe is eaten until the fingers rest.
 */
export class Swipe {
  #x = 0;
  #y = 0;
  #mode: "undecided" | "ours" | "not" | "done" = "undecided";
  #last = -Infinity;
  /** Which way the fingers move, while a gesture is ours: -1 left, 1 right. */
  #fingers = 0;

  /**
   * Reads one wheel event. `scrolls(dx)` says whether what is under the
   * pointer can still scroll that way. Returns the direction to go once, and
   * whether the event belongs to the swipe (the page should not scroll).
   */
  wheel(event: WheelLike, scrolls: (dx: number) => boolean): { go: Direction | null; ours: boolean } {
    if (event.timeStamp - this.#last > GESTURE_GAP_MS) this.reset();
    this.#last = event.timeStamp;
    const scale = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? 400 : 1;
    this.#x += event.deltaX * scale;
    this.#y += event.deltaY * scale;
    if (this.#mode === "done") return { go: null, ours: true };
    if (this.#mode === "not") return { go: null, ours: false };
    if (this.#mode === "undecided") {
      if (event.ctrlKey || event.shiftKey) {
        this.#mode = "not";
        return { go: null, ours: false };
      }
      if (Math.abs(this.#x) + Math.abs(this.#y) < DECIDE_DISTANCE) return { go: null, ours: false };
      const sideways = Math.abs(this.#x) > 2 * Math.abs(this.#y);
      this.#mode = sideways && !scrolls(Math.sign(this.#x)) ? "ours" : "not";
      if (this.#mode === "not") return { go: null, ours: false };
      // The content scrolls opposite to the fingers when scrolling is natural (the Mac's default).
      const natural = event.webkitDirectionInvertedFromDevice ?? true;
      this.#fingers = Math.sign(this.#x) * (natural ? -1 : 1);
    }
    if (Math.abs(this.#x) < SWIPE_DISTANCE) return { go: null, ours: true };
    this.#mode = "done";
    return { go: this.#fingers > 0 ? "back" : "forward", ours: true };
  }

  /** How far the current sideways swipe is, 0 to 1, and its way; null while no swipe runs. */
  get progress(): { direction: Direction; amount: number } | null {
    if (this.#mode !== "ours") return null;
    return {
      direction: this.#fingers > 0 ? "back" : "forward",
      amount: Math.min(1, Math.abs(this.#x) / SWIPE_DISTANCE),
    };
  }

  reset(): void {
    this.#x = 0;
    this.#y = 0;
    this.#mode = "undecided";
    this.#fingers = 0;
  }
}

/** Whether an element from `target` up can still scroll sideways the way `dx` (-1 left, 1 right) says. */
export function scrollsSideways(target: Element | null, dx: number): boolean {
  for (let el: Element | null = target; el && el !== document.documentElement; el = el.parentElement) {
    if (el.scrollWidth <= el.clientWidth + 1) continue;
    const overflow = getComputedStyle(el).overflowX;
    if (overflow !== "auto" && overflow !== "scroll") continue;
    const left = el.scrollLeft;
    if (dx < 0 ? left > 0 : left + el.clientWidth < el.scrollWidth - 1) return true;
  }
  return false;
}
