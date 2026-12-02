// A popover's place (the `.place` its opener positions next to itself) stays
// inside what can show it: the nearest box that clips it (an island) or the
// window. It moves sideways first and narrows only when it is wider than that
// box. A menu opened from a button near an island's edge, or from the top bar
// in a narrow window, was cut off or ran past the window.

/** The gap kept from the box's edges (--sp-2). */
const MARGIN = 8;

/** The left and right edges of the nearest ancestor that clips, within the window. */
function room(node: HTMLElement): { left: number; right: number } {
  let left = 0;
  let right = window.innerWidth;
  for (let box = node.parentElement; box; box = box.parentElement) {
    if (getComputedStyle(box).overflowX === "visible") continue;
    const r = box.getBoundingClientRect();
    left = Math.max(left, r.left);
    right = Math.min(right, r.right);
    break;
  }
  return { left, right };
}

/** Moves (and if need be narrows) `node` so that it lies within its room; again when the window resizes. */
export function inside(node: HTMLElement): () => void {
  const keep = (): void => {
    node.style.translate = "";
    node.style.maxWidth = "";
    const { left, right } = room(node);
    const wide = right - left - 2 * MARGIN;
    let r = node.getBoundingClientRect();
    if (r.width > wide) {
      node.style.maxWidth = `${Math.max(0, wide)}px`;
      r = node.getBoundingClientRect();
    }
    const shift =
      r.left < left + MARGIN ? left + MARGIN - r.left : r.right > right - MARGIN ? right - MARGIN - r.right : 0;
    if (shift !== 0) node.style.translate = `${Math.round(shift)}px`;
  };
  keep();
  window.addEventListener("resize", keep);
  return () => window.removeEventListener("resize", keep);
}
