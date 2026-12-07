// Whether a conversation that scrolls follows its end. It stops the moment
// the person moves up (wheel, trackpad, keys, a finger or the scroll bar),
// before the scroll itself lands, so text that streams in never pulls the
// view back under their hand. It follows again once they are back at the end.

/** This close to the end, moving down (or letting go there) follows the end again. */
export const BACK_PX = 16;

/** Keys that move a scroller up. */
const UP_KEYS = new Set(["ArrowUp", "PageUp", "Home"]);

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
  destroy(): void;
}

/**
 * Watches `box`, the element that scrolls, and says through `changed` when it stops or starts
 * following its end.
 */
export function followEnd(box: HTMLElement, changed: (following: boolean) => void = () => {}): FollowEnd {
  let following = true;
  let last = box.scrollTop;
  /** A press on the scroller itself (its scroll bar): it follows again only once let go at the end. */
  let held = false;
  let touchY: number | null = null;

  const gap = () => box.scrollHeight - box.scrollTop - box.clientHeight;
  const set = (next: boolean) => {
    if (next === following) return;
    following = next;
    changed(next);
  };
  /** The person moves up: stop following, if there is anywhere up to go. */
  const up = () => {
    if (box.scrollTop > 0) set(false);
  };

  const onwheel = (event: WheelEvent) => {
    if (!event.ctrlKey && event.deltaY < 0) up();
  };
  const onkeydown = (event: KeyboardEvent) => {
    if (typing(event.target) || event.altKey || event.ctrlKey || event.metaKey) return;
    if (UP_KEYS.has(event.key) || (event.key === " " && event.shiftKey)) up();
  };
  const ontouchstart = (event: TouchEvent) => {
    touchY = event.touches[0]?.clientY ?? null;
  };
  const ontouchmove = (event: TouchEvent) => {
    const y = event.touches[0]?.clientY;
    if (touchY !== null && y !== undefined && y > touchY) up();
    touchY = y ?? null;
  };
  const onpointerdown = (event: PointerEvent) => {
    if (event.target !== box) return;
    held = true;
    up();
  };
  const onpointerup = () => {
    if (!held) return;
    held = false;
    if (gap() <= BACK_PX) set(true);
  };
  const onscroll = () => {
    const top = box.scrollTop;
    if (top < last - 1 && gap() > 1) set(false);
    else if (top >= last && !held && gap() <= BACK_PX) set(true);
    last = top;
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
      if (!following) return;
      box.scrollTop = box.scrollHeight;
      last = box.scrollTop;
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
