// When the window turns light or dark or takes another theme, it fades
// between the two instead of changing its whole brightness in one frame (a sudden flip of
// the whole screen hurts people with photosensitivity or migraine). Colours
// only, nothing moves, so it stays with reduced motion too.

import { beforeLookChange } from "../look/look.svelte";

/** How long the colours take to settle. */
export const FADE_MS = 250;

/** Fades the window's colours on each change of its look (`beforeLookChange`). */
export function fadeSchemeChanges(
  root: HTMLElement = document.documentElement,
  before: (f: () => void) => () => void = beforeLookChange,
): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const change = (): void => {
    // Set just before the new look is drawn: the new colours start their
    // transition from the old ones.
    root.dataset.schemeFade = "";
    clearTimeout(timer);
    timer = setTimeout(() => delete root.dataset.schemeFade, FADE_MS + 50);
  };
  const off = before(change);
  return () => {
    off();
    clearTimeout(timer);
  };
}
