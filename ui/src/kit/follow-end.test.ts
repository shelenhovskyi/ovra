import { afterEach, expect, it } from "vitest";
import { followEnd } from "./follow-end";

afterEach(() => document.body.replaceChildren());

/** A scroller 100 px tall over `height` px of content (jsdom draws nothing). */
function scroller(height: number) {
  const box = document.body.appendChild(document.createElement("div"));
  let top = 0;
  const content = { height };
  Object.defineProperty(box, "clientHeight", { get: () => 100 });
  Object.defineProperty(box, "scrollHeight", { get: () => content.height });
  Object.defineProperty(box, "scrollTop", {
    get: () => top,
    set: (v: number) => {
      top = Math.max(0, Math.min(v, content.height - 100));
    },
  });
  const scrollTo = (v: number) => {
    box.scrollTop = v;
    box.dispatchEvent(new Event("scroll"));
  };
  return { box, content, scrollTo };
}

it("stops following at the first move up, before the scroll lands, and again once back at the end", () => {
  const { box, content, scrollTo } = scroller(1000);
  const changes: boolean[] = [];
  const f = followEnd(box, (on) => changes.push(on));
  f.toEnd();
  expect(box.scrollTop).toBe(900);

  // A trackpad's few pixels up: text streaming in no longer pulls the view down.
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: -3 }));
  expect(f.following).toBe(false);
  scrollTo(897);
  content.height = 1200;
  f.keep();
  expect(box.scrollTop).toBe(897);

  // Moving down near the end follows again.
  scrollTo(1100);
  expect(f.following).toBe(true);
  content.height = 1300;
  f.keep();
  expect(box.scrollTop).toBe(1200);
  expect(changes).toEqual([false, true]);
  f.destroy();
});

it("stops on keys up and on a drag up of the scroll bar, not on keys typed in a field", () => {
  const { box, scrollTo } = scroller(1000);
  const f = followEnd(box);
  f.toEnd();
  const field = box.appendChild(document.createElement("textarea"));
  field.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowUp", bubbles: true }));
  expect(f.following).toBe(true);
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "PageUp" }));
  expect(f.following).toBe(false);

  f.toEnd();
  // A press on the scroller itself (its bar) holds it until let go at the end.
  box.dispatchEvent(new Event("pointerdown"));
  expect(f.following).toBe(false);
  scrollTo(500);
  scrollTo(900);
  expect(f.following).toBe(false);
  window.dispatchEvent(new Event("pointerup"));
  expect(f.following).toBe(true);
  f.destroy();
});

it("keeps following when nothing is above to go to, or the content shrinks under the end", () => {
  const { box, content, scrollTo } = scroller(1000);
  const f = followEnd(box);
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: -3 }));
  expect(f.following).toBe(true);
  f.toEnd();
  content.height = 800;
  scrollTo(box.scrollTop);
  expect(f.following).toBe(true);
  f.destroy();
});
