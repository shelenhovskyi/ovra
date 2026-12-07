import { afterEach, expect, it, vi } from "vitest";
import { longPress } from "./press";

afterEach(() => vi.useRealTimers());

function press(node: HTMLElement, type: string, pointerType: string, x = 0): void {
  const event = new Event(type, { bubbles: true, cancelable: true });
  Object.assign(event, { pointerType, clientX: x, clientY: 0 });
  node.dispatchEvent(event);
}

it("opens on a held touch, not on a scroll, and leaves a mouse's right click its menu", () => {
  vi.useFakeTimers();
  const node = document.createElement("div");
  const then = vi.fn();
  const stop = longPress(node, then);
  press(node, "pointerdown", "touch");
  vi.advanceTimersByTime(450);
  expect(then).toHaveBeenCalledTimes(1);
  // Moving is scrolling.
  press(node, "pointerdown", "touch");
  press(node, "pointermove", "touch", 30);
  vi.advanceTimersByTime(450);
  expect(then).toHaveBeenCalledTimes(1);
  // A mouse: no hold, and the right click's menu stays.
  press(node, "pointerdown", "mouse");
  vi.advanceTimersByTime(450);
  const menu = new Event("contextmenu", { cancelable: true });
  node.dispatchEvent(menu);
  expect(menu.defaultPrevented).toBe(false);
  expect(then).toHaveBeenCalledTimes(1);
  stop();
});
