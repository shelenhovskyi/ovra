// Work that waits for the window to draw what it shows now: a long
// conversation shows its last screen at once and draws the rest a little
// at a time, one step after each frame, so no step holds up a frame
// (tests/e2e/ux/switch.ts).

/**
 * Runs `step` once each frame is drawn, until it returns false; the returned
 * function stops it.
 */
export function afterEachFrame(step: () => boolean): () => void {
  let frame = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stopped = false;
  const next = (): void => {
    frame = requestAnimationFrame(() => {
      // A task set from the frame's callbacks runs once that frame is drawn.
      timer = setTimeout(() => {
        if (!stopped && step()) next();
      });
    });
  };
  next();
  return () => {
    stopped = true;
    cancelAnimationFrame(frame);
    clearTimeout(timer);
  };
}
