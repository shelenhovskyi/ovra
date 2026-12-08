import { afterEach, expect, it } from "vitest";
import { followEnd, readHere } from "./follow-end";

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

// Under load a scroll lands a frame before its event: text that comes in between must not leave
// the person, back at the end, unfollowed with the end moving away under them.
it("a move down to the end follows again though text came between the scroll and its event", () => {
  const { box, content, scrollTo } = scroller(1000);
  const f = followEnd(box);
  f.toEnd();
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: -30 }));
  scrollTo(870);
  expect(f.following).toBe(false);

  // Down to the end; a line comes and is kept before the scroll event.
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: 100000 }));
  box.scrollTop = 900;
  content.height = 1040;
  f.keep();
  expect(f.following).toBe(true);
  expect(box.scrollTop).toBe(940);

  // The same with the event first, before the line is kept.
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: -30 }));
  scrollTo(910);
  expect(f.following).toBe(false);
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "End" }));
  box.scrollTop = 940;
  content.height = 1080;
  box.dispatchEvent(new Event("scroll"));
  expect(f.following).toBe(true);
  expect(box.scrollTop).toBe(980);

  // A move down that stops short of the end stays where it is.
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: -300 }));
  scrollTo(600);
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: 100 }));
  scrollTo(700);
  content.height = 1120;
  f.keep();
  expect(f.following).toBe(false);
  expect(box.scrollTop).toBe(700);
  f.destroy();
});

/** A press at `x` px from the scroller's left edge (its bar starts at 100). */
function press(x: number): Event {
  const event = new Event("pointerdown");
  Object.defineProperty(event, "offsetX", { value: x });
  return event;
}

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
  // A press between the lines moves nothing; one on the scroll bar holds it until let go at the end.
  box.dispatchEvent(press(40));
  window.dispatchEvent(new Event("pointerup"));
  expect(f.following).toBe(true);
  box.dispatchEvent(press(105));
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

it("keeps following on a wheel inside a code block that scrolls, and on a tap's jitter", () => {
  const { box } = scroller(1000);
  const f = followEnd(box);
  f.toEnd();
  const code = box.appendChild(document.createElement("pre"));
  Object.defineProperty(code, "clientHeight", { value: 200 });
  Object.defineProperty(code, "scrollHeight", { value: 600 });
  code.scrollTop = 50;
  code.dispatchEvent(new WheelEvent("wheel", { deltaY: -3, bubbles: true }));
  expect(f.following).toBe(true);
  const touch = (type: string, y: number) => {
    const event = new Event(type);
    Object.defineProperty(event, "touches", { value: [{ clientY: y }] });
    box.dispatchEvent(event);
  };
  touch("touchstart", 300);
  touch("touchmove", 303);
  expect(f.following).toBe(true);
  touch("touchmove", 320);
  expect(f.following).toBe(false);
  f.destroy();
});

it("keeps a place a script scrolled to before its scroll event, and follows again once the end comes to the view", () => {
  const { box, content, scrollTo } = scroller(1000);
  const f = followEnd(box);
  f.toEnd();
  // Find put a match in view: the next bit of text does not pull it away.
  readHere(box.appendChild(document.createElement("p")));
  box.scrollTop = 400;
  content.height = 1100;
  f.keep();
  expect(box.scrollTop).toBe(400);
  expect(f.following).toBe(false);
  // The person reads near the end; what was under them goes, and the view lands at the end.
  scrollTo(970);
  expect(f.following).toBe(false);
  content.height = 1050;
  scrollTo(950);
  expect(f.following).toBe(true);
  f.destroy();
});

it("keeps the end in view when the content shrinks under it and grows again before the scroll event", () => {
  const { box, content } = scroller(1000);
  const changes: boolean[] = [];
  const f = followEnd(box, (on) => changes.push(on));
  f.toEnd();
  // Steps fold, then the final answer is drawn: the view was pulled up by the fold, not by the person.
  content.height = 600;
  box.scrollTop = 900;
  content.height = 1100;
  box.dispatchEvent(new Event("scroll"));
  expect(f.following).toBe(true);
  expect(box.scrollTop).toBe(1000);
  // The same with the next line kept before the scroll event came.
  content.height = 700;
  box.scrollTop = 1000;
  content.height = 1200;
  f.keep();
  expect(box.scrollTop).toBe(1100);
  // A move up just after a key in the log (Tab to a link above) is the person's: that place stays.
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "Tab" }));
  box.scrollTop = 500;
  box.dispatchEvent(new Event("scroll"));
  expect(f.following).toBe(false);
  expect(changes).toEqual([false]);
  f.destroy();
});

it("a press in the log, then a move up while text comes in, stays where it went (a link to a heading)", () => {
  const { box, content, scrollTo } = scroller(1000);
  const f = followEnd(box);
  f.toEnd();
  box.dispatchEvent(press(40));
  window.dispatchEvent(new Event("pointerup"));
  content.height = 1100;
  scrollTo(300);
  expect(f.following).toBe(false);
  f.destroy();
});
