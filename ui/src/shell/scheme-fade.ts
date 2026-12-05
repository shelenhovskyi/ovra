// When the system turns light or dark, the window fades between the two
// instead of changing its whole brightness in one frame (a sudden flip of
// the whole screen hurts people with photosensitivity or migraine). Colours
// only, nothing moves, so it stays with reduced motion too.

/** How long the colours take to settle. */
export const FADE_MS = 250;

/** Fades the window's colours on each change of the system's light or dark scheme. */
export function fadeSchemeChanges(root: HTMLElement = document.documentElement): () => void {
  if (typeof matchMedia !== "function") return () => {};
  const query = matchMedia("(prefers-color-scheme: dark)");
  let timer: ReturnType<typeof setTimeout> | undefined;
  const change = (): void => {
    // Set while the media query reports its change, before the next style
    // update: the new colours start their transition from the old ones.
    root.dataset.schemeFade = "";
    clearTimeout(timer);
    timer = setTimeout(() => delete root.dataset.schemeFade, FADE_MS + 50);
  };
  query.addEventListener("change", change);
  return () => {
    query.removeEventListener("change", change);
    clearTimeout(timer);
  };
}
