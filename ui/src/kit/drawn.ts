// The focus for something that may not be drawn yet: a review bar that loads
// its review a moment after its task opens, or redraws its button while the
// side is open. `holder` takes the focus meanwhile, and the thing takes it
// from the holder as soon as it is drawn, for up to a second, unless the
// person has moved the focus elsewhere by then.

const WAIT_MS = 1000;

/** Focuses what `find` finds, else `holder`, then moves on to it once drawn. */
export function focusWhenDrawn(find: () => HTMLElement | null, holder: HTMLElement | null): void {
  const found = find();
  (found ?? holder)?.focus();
  if (found) return;
  const waiting = (): boolean => {
    const active = document.activeElement;
    return !active || active === document.body || active === holder;
  };
  const watch = new MutationObserver(() => {
    if (!waiting()) return stop();
    const drawn = find();
    if (!drawn) return;
    stop();
    drawn.focus();
  });
  const timer = setTimeout(() => stop(), WAIT_MS);
  const stop = (): void => {
    watch.disconnect();
    clearTimeout(timer);
  };
  watch.observe(document.body, { childList: true, subtree: true });
}
