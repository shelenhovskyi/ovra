// A conversation that keeps its end in view without guessing who moved it.
//
// The scroller is a `flex-direction: column-reverse` box around one child
// that holds the conversation in its usual order. Its scroll position then
// counts from the end: 0 at the end, negative above it. Text streaming in,
// a step group folding or a streamed answer replaced by its final text all
// leave the view at the end by themselves, in every engine, though WebKit
// (the macOS app's window) has no scroll anchoring
// (tests/e2e/ux/column-reverse.ts measured it).
//
// Away from the end the person reads, and there the box would let what
// grows below them push their lines up. So while they read, the line at the
// top of the view is held where it is as the content changes: a layout
// change moves it, a scroll does not (its place in the content plus the
// scroll position stays the same when only the scroll moved).
//
// Whether the view follows the end is read from where it is, never from
// who moved it: at the end (within a few pixels) it follows.

/** This close to the end the view follows it. */
const NEAR_PX = 16;
/**
 * For this long after the person's own wheel, finger or key in the box, the line read is not held:
 * setting the scroll position then would cut their scroll short (WebKit scrolls off the main
 * thread and drops the rest of a wheel's scroll when a script sets the position).
 */
const HANDS_MS = 200;
/** The event a script sends from where it is about to scroll the log to (find): the place stays. */
const READ_HERE = "ovra-read-here";

/** Says to the log around `el` that a script is about to bring `el` into view: it stops following. */
export function readHere(el: Element): void {
  el.dispatchEvent(new Event(READ_HERE, { bubbles: true }));
}

/** Whether `box` scrolls from its end (an end box): its scroll position is then 0 at the end, negative above. */
const fromEnd = (box: HTMLElement) => box.style.flexDirection === "column-reverse";

/** How far `box` is scrolled from its content's top, whichever end it scrolls from. */
export function scrolledFromTop(box: HTMLElement): number {
  return fromEnd(box) ? box.scrollHeight - box.clientHeight + box.scrollTop : box.scrollTop;
}

/** Scrolls `box` to `top` px from its content's top, whichever end it scrolls from. */
export function scrollFromTop(box: HTMLElement, top: number): void {
  const to = Math.max(0, top);
  box.scrollTop = fromEnd(box) ? to - (box.scrollHeight - box.clientHeight) : to;
}

export interface EndBox {
  /** True while the view keeps to the end. */
  readonly following: boolean;
  /** How far the view is from the content's top, px (0 at the top). */
  readonly fromTop: number;
  /** Brings the view to the end and follows it again. */
  toEnd(): void;
  /** After the content changed: at the end nothing to do; away from it, the line read stays put. */
  keep(): void;
  /** Stops following: something is about to scroll the log to a place inside it (a quote, a find). */
  stop(): void;
  /** Scrolls so `el` stands `room` px under the view's top; false when it already fits above the end. */
  showAtTop(el: Element, room: number): boolean;
  destroy(): void;
}

type Anchor = { el: Element; at: number };

/**
 * Makes `box` (the element that scrolls, with one child: the content) keep its end, and says
 * through `changed` when it stops or starts following it. `lines()` are the content's lines
 * whose places are held while the person reads (by default the content's children).
 */
export function endBox(
  box: HTMLElement,
  changed: (following: boolean) => void = () => {},
  lines: () => Iterable<Element> = () => box.firstElementChild?.children ?? [],
): EndBox {
  const content = box.firstElementChild as HTMLElement | null;
  const style = box.style;
  const before = { display: style.display, flexDirection: style.flexDirection };
  style.display = "flex";
  style.flexDirection = "column-reverse";
  // A short conversation starts at the top, as before; a long one scrolls from its end.
  const kept = content ? { flex: content.style.flex, marginBottom: content.style.marginBottom } : null;
  if (content) {
    content.style.flex = "none";
    content.style.marginBottom = "auto";
  }

  const gap = () => Math.max(0, -box.scrollTop);
  let following = true;
  let anchor: Anchor | null = null;
  let handsAt = Number.NEGATIVE_INFINITY;

  const set = (next: boolean) => {
    if (next === following) return;
    following = next;
    changed(next);
  };
  /** Where `el` stands in the content: the same after a scroll, moved by a change above it. */
  const place = (el: Element) => el.getBoundingClientRect().top + box.scrollTop;
  /** The first line that reaches into the view, held while the person reads. */
  const pick = () => {
    const top = box.getBoundingClientRect().top;
    for (const el of lines()) {
      const r = el.getBoundingClientRect();
      if (r.height > 0 && r.bottom > top) {
        anchor = { el, at: place(el) };
        return;
      }
    }
    anchor = null;
  };

  let lastTop = box.scrollTop;
  const onscroll = () => {
    const down = box.scrollTop > lastTop;
    lastTop = box.scrollTop;
    set(gap() <= NEAR_PX);
    if (!following) pick();
    // Moving down into the last few pixels is the end: land on it, as a line streaming in would
    // otherwise leave the view those pixels short.
    else if (down && gap() > 0) box.scrollTop = lastTop = 0;
  };
  const onreadhere = () => set(false);
  const onhands = () => {
    handsAt = performance.now();
  };
  // A wheel down past the end, or End, asks for the end: WebKit animates a wheel's scroll toward
  // a place counted from the top, which text streaming in moves away from the end it aimed at.
  const onwheel = (event: WheelEvent) => {
    const scale = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? box.clientHeight : 1;
    if (!event.ctrlKey && event.deltaY > 0 && event.deltaY * scale >= gap() - NEAR_PX) toEnd();
  };
  const onkeydown = (event: KeyboardEvent) => {
    if (event.key === "End" && !event.altKey && !event.ctrlKey && !event.metaKey && event.target === box) toEnd();
  };
  const HANDS = ["wheel", "touchmove", "keydown", "pointerdown"] as const;
  box.addEventListener("scroll", onscroll, { passive: true });
  box.addEventListener(READ_HERE, onreadhere);
  for (const type of HANDS) box.addEventListener(type, onhands, { passive: true });
  box.addEventListener("wheel", onwheel, { passive: true });
  box.addEventListener("keydown", onkeydown);

  function toEnd(): void {
    box.scrollTop = 0;
    anchor = null;
    set(true);
  }

  return {
    get following() {
      return following;
    },
    get fromTop() {
      return Math.max(0, scrolledFromTop(box));
    },
    toEnd,
    keep() {
      // Where the view is now decides, not the last scroll event: a scroll may land before its event.
      set(gap() <= NEAR_PX);
      if (following) {
        if (gap() > 0) box.scrollTop = 0;
        return;
      }
      const held = anchor;
      if (!held?.el.isConnected || performance.now() - handsAt < HANDS_MS) return pick();
      const moved = place(held.el) - held.at;
      if (Math.abs(moved) >= 1) box.scrollTop += moved;
      anchor = { el: held.el, at: place(held.el) };
    },
    stop() {
      set(false);
      pick();
    },
    showAtTop(el, room) {
      const to = box.scrollTop + el.getBoundingClientRect().top - box.getBoundingClientRect().top - room;
      // What follows it fits on screen: the end is the place.
      if (to >= -1) return false;
      box.scrollTop = to;
      set(gap() <= NEAR_PX);
      if (!following) pick();
      return true;
    },
    destroy() {
      box.removeEventListener("scroll", onscroll);
      box.removeEventListener(READ_HERE, onreadhere);
      for (const type of HANDS) box.removeEventListener(type, onhands);
      box.removeEventListener("wheel", onwheel);
      box.removeEventListener("keydown", onkeydown);
      style.display = before.display;
      style.flexDirection = before.flexDirection;
      if (content && kept) {
        content.style.flex = kept.flex;
        content.style.marginBottom = kept.marginBottom;
      }
    },
  };
}
