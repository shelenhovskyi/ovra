// A long press on a phone (and the context menu a touch press can turn into):
// what opens a message's reactions. A mouse's right click keeps its menu.

/** How long a press must last. */
const HOLD_MS = 450;
/** Moving further than this is a scroll, not a press. */
const SLOP_PX = 10;

/** Calls `then` on a long press of `node`; the returned function stops listening. */
export function longPress(node: HTMLElement, then: () => void): () => void {
  let timer: ReturnType<typeof setTimeout> | undefined;
  let start: { x: number; y: number } | null = null;
  let touch = false;
  const cancel = () => {
    clearTimeout(timer);
    start = null;
  };
  const down = (event: PointerEvent) => {
    touch = event.pointerType !== "mouse";
    if (!touch) return;
    start = { x: event.clientX, y: event.clientY };
    timer = setTimeout(() => {
      start = null;
      then();
    }, HOLD_MS);
  };
  const move = (event: PointerEvent) => {
    if (start && Math.hypot(event.clientX - start.x, event.clientY - start.y) > SLOP_PX) cancel();
  };
  const menu = (event: Event) => {
    if (!touch) return;
    event.preventDefault();
    cancel();
    then();
  };
  node.addEventListener("pointerdown", down);
  node.addEventListener("pointermove", move);
  node.addEventListener("pointerup", cancel);
  node.addEventListener("pointercancel", cancel);
  node.addEventListener("contextmenu", menu);
  return () => {
    cancel();
    node.removeEventListener("pointerdown", down);
    node.removeEventListener("pointermove", move);
    node.removeEventListener("pointerup", cancel);
    node.removeEventListener("pointercancel", cancel);
    node.removeEventListener("contextmenu", menu);
  };
}
