// Whether a conversation that scrolls follows its end. It stops the moment
// the person moves up (wheel, trackpad, keys, a finger or the scroll bar),
// before the scroll itself lands, so text that streams in never pulls the
// view back under their hand. It follows again once they are back at the end.

/** This close to the end, moving down (or letting go there) follows the end again. */
const BACK_PX = 16;
/** A finger travels this far down before it counts as a move up, not a tap. */
const TOUCH_PX = 8;

/** Keys that move a scroller up. */
const UP_KEYS = new Set(["ArrowUp", "PageUp", "Home"]);
/** Keys that move a scroller down. */
const DOWN_KEYS = new Set(["ArrowDown", "PageDown", "End"]);

/** Something inside `box`, at or around `target`, that scrolls up itself (a long code block): the log stays. */
function innerScrollsUp(target: EventTarget | null, box: HTMLElement): boolean {
  for (let el = target instanceof Element ? target : null; el && el !== box; el = el.parentElement)
    if (el.scrollTop > 0 && el.scrollHeight > el.clientHeight) return true;
  return false;
}

/** Keys typed into a field move its caret, not the log around it. */
function typing(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable || target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement)
  );
}

export interface FollowEnd {
  /** True while the view keeps to the end. */
  readonly following: boolean;
  /** Brings the view to the end and follows it again. */
  toEnd(): void;
  /** Scrolls to the end only while following. */
  keep(): void;
  /** Stops following: something is about to scroll the log to a place inside it (a quote, a find). */
  stop(): void;
  destroy(): void;
}

/**
 * Watches `box`, the element that scrolls, and says through `changed` when it stops or starts
 * following its end.
 */
export function followEnd(box: HTMLElement, changed: (following: boolean) => void = () => {}): FollowEnd {
  let following = true;
  let last = box.scrollTop;
  /**
   * How tall the content was when the person last moved down (wheel or keys), or null since they
   * moved up: text may come between their scroll landing and its event.
   */
  let downAt: number | null = null;
  /** A press on the scroll bar: it follows again only once let go at the end. */
  let held = false;
  let touchY: number | null = null;

  const gap = () => box.scrollHeight - box.scrollTop - box.clientHeight;
  const set = (next: boolean) => {
    if (next === following) return;
    following = next;
    changed(next);
  };
  /**
   * The person moved down, to where the end was when they did: a scroll lands, then its event
   * comes a frame later, and text streaming in meanwhile must not leave them short of the end.
   */
  const downToEnd = (top: number) => downAt !== null && top > last + 1 && top + box.clientHeight >= downAt - BACK_PX;
  const down = () => {
    downAt = box.scrollHeight;
  };
  /** The person moves up: stop following, if there is anywhere up to go. */
  const up = () => {
    downAt = null;
    if (box.scrollTop > 0) set(false);
  };

  const onwheel = (event: WheelEvent) => {
    held = false;
    if (!event.ctrlKey && event.deltaY < 0 && !innerScrollsUp(event.target, box)) up();
    else if (!event.ctrlKey && event.deltaY > 0) down();
  };
  const onkeydown = (event: KeyboardEvent) => {
    held = false;
    if (typing(event.target) || event.altKey || event.ctrlKey || event.metaKey) return;
    if (UP_KEYS.has(event.key) || (event.key === " " && event.shiftKey)) up();
    else if (DOWN_KEYS.has(event.key) || event.key === " ") down();
  };
  const ontouchstart = (event: TouchEvent) => {
    touchY = event.touches[0]?.clientY ?? null;
  };
  const ontouchmove = (event: TouchEvent) => {
    const y = event.touches[0]?.clientY;
    if (touchY === null || y === undefined || y - touchY < TOUCH_PX) return;
    touchY = null;
    if (!innerScrollsUp(event.target, box)) up();
  };
  const onpointerdown = (event: PointerEvent) => {
    // Only the scroll bar: a press on the log's own background between its lines moves nothing.
    // Overlay scroll bars (macOS) take no width; there the scroll that follows tells.
    if (event.target === box && event.offsetX >= box.clientWidth) held = true;
  };
  const onpointerup = () => {
    if (!held) return;
    held = false;
    if (gap() <= BACK_PX) set(true);
  };
  const onscroll = () => {
    const top = box.scrollTop;
    const left = gap();
    const short = !held && left > BACK_PX && downToEnd(top);
    if (!held && (left <= 1 || (top >= last && left <= BACK_PX) || short)) set(true);
    else if (top < last - 1) set(false);
    last = top;
    // What came after the end it reached comes into view too.
    if (short) {
      box.scrollTop = box.scrollHeight;
      last = box.scrollTop;
    }
  };

  box.addEventListener("wheel", onwheel, { passive: true });
  box.addEventListener("keydown", onkeydown);
  box.addEventListener("touchstart", ontouchstart, { passive: true });
  box.addEventListener("touchmove", ontouchmove, { passive: true });
  box.addEventListener("pointerdown", onpointerdown);
  window.addEventListener("pointerup", onpointerup);
  window.addEventListener("pointercancel", onpointerup);
  box.addEventListener("scroll", onscroll, { passive: true });

  return {
    get following() {
      return following;
    },
    toEnd() {
      box.scrollTop = box.scrollHeight;
      last = box.scrollTop;
      set(true);
    },
    keep() {
      const top = box.scrollTop;
      if (!following && !held && downToEnd(top)) set(true);
      // Moved up by a script (find, a quote) before its scroll event came: that place stays.
      else if (top < last - 1 && gap() > 1) set(false);
      if (!following || held) return;
      box.scrollTop = box.scrollHeight;
      last = box.scrollTop;
    },
    stop() {
      set(false);
    },
    destroy() {
      box.removeEventListener("wheel", onwheel);
      box.removeEventListener("keydown", onkeydown);
      box.removeEventListener("touchstart", ontouchstart);
      box.removeEventListener("touchmove", ontouchmove);
      box.removeEventListener("pointerdown", onpointerdown);
      window.removeEventListener("pointerup", onpointerup);
      window.removeEventListener("pointercancel", onpointerup);
      box.removeEventListener("scroll", onscroll);
    },
  };
}
