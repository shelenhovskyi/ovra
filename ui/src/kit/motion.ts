// Motion that CSS alone cannot draw (docs/design/tokens.md, "Motion"): a
// thing that moves to another place glides there from where it was (FLIP),
// and a new one rises into place. Durations come from the CSS tokens, so
// reduced motion, which sets them to 0, turns this off too.

import { tick } from "svelte";

/** A duration token (`--dur-3`) in milliseconds; 0 where it cannot be read. */
export function duration(token: string): number {
  if (typeof getComputedStyle !== "function") return 0;
  const value = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
  const ms = Number.parseFloat(value);
  if (!Number.isFinite(ms)) return 0;
  return value.endsWith("ms") ? ms : ms * 1000;
}

function easing(): string {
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

/**
 * Each element in `now` whose place in the layout changed since `before`
 * glides from where it was drawn to where it is now; one that was not there
 * rises in. A glide under way to the same place goes on undisturbed.
 * Returns how many elements start moving. Does nothing without the Web
 * Animations API or with the durations at 0 (reduced motion).
 */
export function glide(now: ReadonlyMap<string, HTMLElement>, before: ReadonlyMap<string, Place>): number {
  const ms = duration("--dur-4");
  if (ms === 0) return 0;
  const ease = easing();
  let moving = 0;
  for (const [key, element] of now) {
    if (typeof element.animate !== "function") return moving;
    const old = before.get(key);
    if (!old) {
      const frames = [
        { opacity: 0, transform: "translateY(8px)" },
        { opacity: 1, transform: "none" },
      ];
      element.animate(frames, { id: GLIDE, duration: duration("--dur-3"), easing: ease });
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

/** Runs `change` as a view transition (the browser morphs between the two frames) where there is one and motion is on. */
export function morph(change: () => void): void {
  const start = (document as Document & { startViewTransition?: (update: () => Promise<void>) => unknown })
    .startViewTransition;
  if (typeof start !== "function" || duration("--dur-3") === 0) {
    change();
    return;
  }
  // The new frame is taken once Svelte has drawn the change.
  start.call(document, async () => {
    change();
    await tick();
  });
}

/**
 * Runs `then` once the frame with what just changed is on screen. For a
 * small change (the chosen card) before a heavy one (mounting a sheet), so
 * the small one shows at once instead of waiting for the heavy one. Runs at
 * once where nothing paints (tests).
 */
export function afterPaint(then: () => void): void {
  if (typeof requestAnimationFrame !== "function") {
    then();
    return;
  }
  requestAnimationFrame(() => setTimeout(then, 0));
}
