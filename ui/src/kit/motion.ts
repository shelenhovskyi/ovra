// Motion that CSS alone cannot draw (docs/design/tokens.md, "Motion"): a
// thing that moves to another place glides there from where it was (FLIP),
// and a new one rises into place. Only transform and opacity change, so text
// never reflows on the way. Durations come from the CSS tokens, so reduced
// motion, which sets them to 0, turns this off too.

/** A duration token (`--dur-3`) in milliseconds; 0 where it cannot be read. */
export function duration(token: string): number {
  if (typeof getComputedStyle !== "function") return 0;
  const value = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
  const ms = Number.parseFloat(value);
  if (!Number.isFinite(ms)) return 0;
  return value.endsWith("ms") ? ms : ms * 1000;
}

/** The person asked their system for less motion: no blinking cursors either. */
export function motionReduced(): boolean {
  return typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** How script scrolls: smoothly, unless reduced motion set `--dur-3` to 0. */
export function scrollBehavior(): ScrollBehavior {
  return duration("--dur-3") > 0 ? "smooth" : "auto";
}

/** The `--ease-out` token, for motion drawn from script. */
export function easing(): string {
  return getComputedStyle(document.documentElement).getPropertyValue("--ease-out").trim() || "ease-out";
}

/** Where an element is: as drawn (`left`, `top`) and in the layout, without a glide under way (`x`, `y`). */
export type Place = { left: number; top: number; x: number; y: number };

function placeOf(element: Element): Place {
  const rect = element.getBoundingClientRect();
  const transform = getComputedStyle(element).transform;
  const shift = transform && transform !== "none" ? new DOMMatrixReadOnly(transform) : null;
  return { left: rect.left, top: rect.top, x: rect.left - (shift?.e ?? 0), y: rect.top - (shift?.f ?? 0) };
}

/** Where each element is now, by key. */
export function measure(elements: ReadonlyMap<string, Element>): Map<string, Place> {
  const places = new Map<string, Place>();
  for (const [key, element] of elements) places.set(key, placeOf(element));
  return places;
}

const GLIDE = "glide";
/** Less than this is a press or rounding, not a move. */
const STILL = 2;
/** How far a new thing rises into place. */
export const RISE = 6;

/**
 * Each element in `now` whose place in the layout changed since `before`
 * glides from where it was drawn to where it is now; one that was not there
 * rises in. A glide under way to the same place goes on undisturbed.
 * Returns how many elements start moving. Does nothing without the Web
 * Animations API or with the durations at 0 (reduced motion).
 */
export function glide(now: ReadonlyMap<string, HTMLElement>, before: ReadonlyMap<string, Place>): number {
  const ms = duration("--dur-3");
  if (ms === 0) return 0;
  const ease = easing();
  let moving = 0;
  for (const [key, element] of now) {
    if (typeof element.animate !== "function") return moving;
    const old = before.get(key);
    if (!old) {
      const frames = [
        { opacity: 0, transform: `translateY(${RISE}px)` },
        { opacity: 1, transform: "none" },
      ];
      element.animate(frames, { id: GLIDE, duration: ms, easing: ease });
      moving += 1;
      continue;
    }
    const place = placeOf(element);
    if (Math.abs(place.x - old.x) < STILL && Math.abs(place.y - old.y) < STILL) continue;
    // From where it was drawn, a glide under way included, to its new place.
    for (const running of element.getAnimations()) if (running.id === GLIDE) running.cancel();
    const frames = [{ transform: `translate(${old.left - place.x}px, ${old.top - place.y}px)` }, { transform: "none" }];
    element.animate(frames, { id: GLIDE, duration: ms, easing: ease });
    moving += 1;
  }
  return moving;
}

/** `element` fades in over `--dur-2`, rising `rise` px; nothing under reduced motion. */
export function appear(element: Element | null | undefined, rise = 0): void {
  const ms = duration("--dur-2");
  if (!element || ms === 0 || typeof element.animate !== "function") return;
  const from = rise ? { opacity: 0, transform: `translateY(${rise}px)` } : { opacity: 0 };
  element.animate([from, { opacity: 1, transform: "none" }], { duration: ms, easing: easing() });
}

/** A box: its edges in window coordinates. */
export type Box = { top: number; right: number; bottom: number; left: number };

/**
 * `element`, now drawn at `to`, opens from `from` to its full size: a mask
 * that grows, so nothing inside is laid out again on the way. Only a box that
 * grows opens; one that shrinks shows at once, as exits do. Returns whether
 * it moves.
 */
export function reveal(element: Element, from: Box, to: Box, radius = "0px"): boolean {
  const ms = duration("--dur-3");
  if (ms === 0 || typeof element.animate !== "function") return false;
  const top = from.top - to.top;
  const right = to.right - from.right;
  const bottom = to.bottom - from.bottom;
  const left = from.left - to.left;
  if (Math.min(top, right, bottom, left) < -STILL || Math.max(top, right, bottom, left) < STILL) return false;
  const inset = (t: number, r: number, b: number, l: number) => `inset(${t}px ${r}px ${b}px ${l}px round ${radius})`;
  element.animate([{ clipPath: inset(top, right, bottom, left) }, { clipPath: inset(0, 0, 0, 0) }], {
    duration: ms,
    easing: easing(),
  });
  return true;
}

/**
 * A Svelte `in:` transition: the element fades in, rising `y` px, over
 * `--dur-3` (0 under reduced motion). Svelte plays it only for what comes
 * after the first draw, so a page that opens shows its lines at once.
 */
export function rise(node: Element, { y = RISE, delay = 0 }: { y?: number; delay?: number } = {}) {
  // Where Web Animations are missing (jsdom), Svelte could not play it: none, as the other motions here.
  const ms = typeof node.animate === "function" ? duration("--dur-3") : 0;
  return {
    // A delay with no duration would only hold the element hidden.
    delay: ms === 0 ? 0 : delay,
    duration: ms,
    easing: (t: number) => 1 - (1 - t) ** 3,
    css: (t: number, u: number) => `opacity: ${t}; transform: translateY(${u * y}px)`,
  };
}
