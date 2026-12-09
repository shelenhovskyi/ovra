// A working ring turns on the compositor (its own layer). WebKit lets such
// an animation stand still once its element was out of sight (scrolled
// away, the window hidden or behind another app) and never starts it again:
// the owner saw a task's ring frozen while the task still worked
// (2026-12-09). `keepTurning` starts the ring's animations again each time
// it comes back into view or the window shows again, in step with the clock
// as every ring turns (`StatusGlyph`).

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

const watched = new Set<Element>();
let observer: IntersectionObserver | null = null;

function shown(): void {
  if (document.visibilityState !== "visible") return;
  for (const node of watched) restart(node);
}

/** Attachment: keeps the ring under `node` turning (`{@attach keepTurning}`). */
export function keepTurning(node: Element): () => void {
  if (typeof IntersectionObserver === "undefined") return () => {};
  if (!observer) {
    observer = new IntersectionObserver((entries) => {
      for (const entry of entries) if (entry.isIntersecting) restart(entry.target);
    });
    document.addEventListener("visibilitychange", shown);
  }
  watched.add(node);
  observer.observe(node);
  return () => {
    watched.delete(node);
    observer?.unobserve(node);
    if (watched.size === 0) {
      observer?.disconnect();
      observer = null;
      document.removeEventListener("visibilitychange", shown);
    }
  };
}
