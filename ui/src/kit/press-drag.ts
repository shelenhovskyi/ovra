// Dragging within the page by the pointer itself. The desktop app's web view
// hands every drag to the app's file-drop handler (Tauri's drag-drop handler
// answers each one, so WebKit never sends `dragover` or `drop` to the page):
// HTML drag and drop moves nothing inside the window there. A drag that starts
// and ends in the page (a project, a tab, a Later row) follows the pointer
// instead; `scripts/check_drag.py` keeps HTML drags to the ones that leave
// the window as files.

/** What a drag does as it goes. */
export type PressDrag = {
  /** The pointer moved far enough: the drag begins. */
  start: () => void;
  /** The pointer is over `at` (the element under it, or null). */
  move: (at: Element | null, event: PointerEvent) => void;
  /** Let go over `at`. */
  drop: (at: Element | null, event: PointerEvent) => void;
  /** After a drop, Escape or a lost pointer: always last. */
  end: () => void;
};

/** How far the pointer moves, in CSS pixels, before a press becomes a drag: less is a click. */
const DRAG_SLOP = 4;

/** The element under a point; jsdom has none. */
function under(x: number, y: number): Element | null {
  return typeof document.elementFromPoint === "function" ? document.elementFromPoint(x, y) : null;
}

/**
 * Follows a press of the primary button from `down`: past `DRAG_SLOP` it is a
 * drag, and the click its release would make is swallowed. A plain click
 * stays a click. `pick` finds what is under the pointer (tests give their own).
 */
export function pressDrag(
  down: PointerEvent,
  drag: PressDrag,
  pick: (x: number, y: number) => Element | null = under,
): void {
  if (down.button !== 0 || down.ctrlKey || down.metaKey || down.altKey || down.shiftKey) return;
  const view = (down.currentTarget instanceof Node ? down.currentTarget.ownerDocument?.defaultView : null) ?? window;
  const doc = view.document;
  let started = false;

  const onmove = (event: PointerEvent): void => {
    if (event.pointerId !== down.pointerId) return;
    if (!started) {
      if (Math.hypot(event.clientX - down.clientX, event.clientY - down.clientY) < DRAG_SLOP) return;
      started = true;
      doc.documentElement.classList.add("press-dragging");
      drag.start();
    }
    event.preventDefault();
    drag.move(pick(event.clientX, event.clientY), event);
  };
  const onup = (event: PointerEvent): void => {
    if (event.pointerId !== down.pointerId) return;
    stop();
    if (!started) return;
    // The release over the dragged thing would click it: that click is the drag's.
    view.addEventListener("click", swallow, { capture: true, once: true });
    view.setTimeout(() => view.removeEventListener("click", swallow, { capture: true }), 0);
    drag.drop(pick(event.clientX, event.clientY), event);
    drag.end();
  };
  const oncancel = (event: PointerEvent): void => {
    if (event.pointerId !== down.pointerId) return;
    stop();
    if (started) drag.end();
  };
  const onkey = (event: KeyboardEvent): void => {
    if (event.code !== "Escape" || !started) return;
    event.preventDefault();
    event.stopPropagation();
    stop();
    drag.end();
  };
  const stop = (): void => {
    view.removeEventListener("pointermove", onmove, true);
    view.removeEventListener("pointerup", onup, true);
    view.removeEventListener("pointercancel", oncancel, true);
    view.removeEventListener("keydown", onkey, true);
    doc.documentElement.classList.remove("press-dragging");
  };
  view.addEventListener("pointermove", onmove, true);
  view.addEventListener("pointerup", onup, true);
  view.addEventListener("pointercancel", oncancel, true);
  view.addEventListener("keydown", onkey, true);
}

function swallow(event: Event): void {
  event.preventDefault();
  event.stopPropagation();
}
