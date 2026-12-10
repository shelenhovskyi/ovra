// A working ring turns on the compositor (its own layer). WebKit lets such
// an animation stand still once its element was out of sight (scrolled
// away, the window hidden or behind another app) and never starts it again:
// the owner saw a task's ring frozen while the task still worked
// (2026-12-09). `keepTurning` starts the ring's animations again each time
// it comes back into view or the window shows again, in step with the clock
// as every ring turns (`StatusGlyph`), and now and then besides (below).

/** One turn of the working ring (StatusGlyph's style). */
export const SPIN_MS = 1100;

/** Where a ring that started at `delayMs` (negative) is in its turn now, in its animation's time. */
export function inStep(now: number, delayMs: number): number {
  return (((now + delayMs) % SPIN_MS) + SPIN_MS) % SPIN_MS;
}

/** Starts `node`'s animations and its children's again, each where the clock says. */
export function restart(node: Element, now = Date.now()): void {
  if (typeof node.getAnimations !== "function") return;
  for (const animation of node.getAnimations({ subtree: true })) {
    // Only the turn: a transition (a plan's arc growing) or another animation keeps its course.
    const name = (animation as Animation & { animationName?: string }).animationName ?? "";
    if (!name.endsWith("spin")) continue;
    const delay = Number(animation.effect?.getTiming().delay ?? 0);
    animation.cancel();
    animation.play();
    animation.currentTime = inStep(now, delay);
  }
}

/**
 * How often every ring is started again anyway. WebKit also stops a ring that
 * never left the view: the owner saw the upper of two task lines in the
 * Coordinator conversation stand still while the lower one turned
 * (2026-12-10), after the conversation grew under it (new lines rose in,
 * the view followed the end). Nothing tells the page that the compositor
 * dropped a turn, so the rings are put back in step now and then; in step,
 * a ring that turns is not seen to move.
 */
export const RESTART_EVERY_MS = 4000;

const watched = new Set<Element>();
let observer: IntersectionObserver | null = null;
let timer: ReturnType<typeof setInterval> | null = null;
let queued = false;

function all(): void {
  queued = false;
  if (document.visibilityState !== "visible") return;
  const now = Date.now();
  for (const node of watched) restart(node, now);
}

/** Starts every ring again once, at the next frame (several causes in one frame start them once). */
function soon(): void {
  if (queued) return;
  queued = true;
  requestAnimationFrame(all);
}

/** Another animation ended (a line rising in, a panel sliding): its layer went, and may have taken a ring's turn with it. */
function ended(event: Event): void {
  const name = (event as AnimationEvent).animationName ?? "";
  if (!name.endsWith("spin")) soon();
}

function stop(): void {
  observer?.disconnect();
  observer = null;
  if (timer !== null) clearInterval(timer);
  timer = null;
  document.removeEventListener("visibilitychange", soon);
  document.removeEventListener("animationend", ended, true);
}

/** Attachment: keeps the ring under `node` turning (`{@attach keepTurning}`). */
export function keepTurning(node: Element): () => void {
  if (typeof IntersectionObserver === "undefined") return () => {};
  if (!observer) {
    observer = new IntersectionObserver((entries) => {
      for (const entry of entries) if (entry.isIntersecting) restart(entry.target);
    });
    document.addEventListener("visibilitychange", soon);
    document.addEventListener("animationend", ended, true);
    timer = setInterval(soon, RESTART_EVERY_MS);
  }
  watched.add(node);
  observer.observe(node);
  return () => {
    watched.delete(node);
    observer?.unobserve(node);
    if (watched.size === 0) stop();
  };
}
