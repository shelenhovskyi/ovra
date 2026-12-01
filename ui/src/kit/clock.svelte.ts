// One clock for every "waiting 9 min" on screen (docs/specs/redesign-board.md,
// Appendix A rule 4): a card and its sheet's header read the same minute, so
// they never say two different times side by side.

const TICK_MS = 30_000;

export const clock = $state({ now: Date.now() });

let users = 0;
let timer: ReturnType<typeof setInterval> | undefined;

/** Keeps `clock.now` moving while something shows a time; returns the stop for `$effect`. */
export function tickClock(): () => void {
  if (users++ === 0) {
    clock.now = Date.now();
    timer = setInterval(() => (clock.now = Date.now()), TICK_MS);
  }
  return () => {
    if (--users === 0) clearInterval(timer);
  };
}
