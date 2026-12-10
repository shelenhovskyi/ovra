import { afterEach, expect, it } from "vitest";
import { endBox, readHere } from "./end-box";

afterEach(() => document.body.replaceChildren());

/**
 * A column-reverse scroller 100 px tall over lines of the given heights (jsdom draws nothing):
 * its scroll position counts from the end, 0 there and negative above it, as browsers do.
 */
function scroller(heights: number[]) {
  const box = document.body.appendChild(document.createElement("div"));
  const content = box.appendChild(document.createElement("div"));
  const lines = heights.map(() => content.appendChild(document.createElement("p")));
  const size = { heights };
  const total = () => size.heights.reduce((a, b) => a + b, 0);
  let top = 0;
  Object.defineProperty(box, "clientHeight", { get: () => 100 });
  Object.defineProperty(box, "scrollHeight", { get: () => Math.max(100, total()) });
  Object.defineProperty(box, "scrollTop", {
    get: () => top,
    set: (v: number) => {
      top = Math.min(0, Math.max(v, 100 - Math.max(100, total())));
    },
  });
  box.getBoundingClientRect = () => ({ top: 0, bottom: 100, height: 100 }) as DOMRect;
  lines.forEach((line, i) => {
    line.getBoundingClientRect = () => {
      // Where the view's top is in the content, then where the line is against it.
      const viewTop = Math.max(100, total()) - 100 + top;
      const y = size.heights.slice(0, i).reduce((a, b) => a + b, 0) - viewTop;
      return { top: y, bottom: y + (size.heights[i] ?? 0), height: size.heights[i] ?? 0 } as DOMRect;
    };
  });
  const scrollTo = (v: number) => {
    box.scrollTop = v;
    box.dispatchEvent(new Event("scroll"));
  };
  return { box, lines, size, scrollTo };
}

it("lays the box out from its end and gives its style back when done", () => {
  const { box } = scroller([50]);
  const keeper = endBox(box);
  expect(box.style.flexDirection).toBe("column-reverse");
  expect((box.firstElementChild as HTMLElement).style.marginBottom).toBe("auto");
  keeper.destroy();
  expect(box.style.flexDirection).toBe("");
  expect((box.firstElementChild as HTMLElement).style.marginBottom).toBe("");
});

it("follows the end by where the view is, never by who moved it", () => {
  const { box, size, scrollTo } = scroller([100, 100, 100, 100, 100]);
  const changes: boolean[] = [];
  const keeper = endBox(box, (on) => changes.push(on));
  expect(keeper.following).toBe(true);
  // Content growing or shrinking under the end leaves the view there: nothing moves it.
  size.heights = [100, 100, 100, 100, 40];
  keeper.keep();
  expect(box.scrollTop).toBe(0);
  size.heights = [100, 100, 100, 100, 300];
  keeper.keep();
  expect(box.scrollTop).toBe(0);
  // A scroll up, by any means, reads; back near the end follows again.
  scrollTo(-200);
  expect(keeper.following).toBe(false);
  scrollTo(-10);
  expect(keeper.following).toBe(true);
  keeper.keep();
  expect(box.scrollTop).toBe(0);
  expect(changes).toEqual([false, true]);
});

it("away from the end, the line read stays put as text grows below it or above it", () => {
  const { box, lines, size, scrollTo } = scroller([100, 100, 100, 100, 100]);
  const keeper = endBox(box);
  scrollTo(-250);
  const read = () => Math.round(lines[2]?.getBoundingClientRect().top ?? Number.NaN);
  const before = read();
  // The answer at the end streams on: without a hold, the lines read would rise.
  size.heights = [100, 100, 100, 100, 400];
  keeper.keep();
  expect(read()).toBe(before);
  // Earlier entries drawn above: the place stays too.
  size.heights = [300, 100, 100, 100, 400];
  keeper.keep();
  expect(read()).toBe(before);
  expect(keeper.following).toBe(false);
});

it("a scroll the person made before the content changed is theirs: only the change is undone", () => {
  const { box, lines, size, scrollTo } = scroller([100, 100, 100, 100, 100]);
  const keeper = endBox(box);
  scrollTo(-250);
  // The scroll lands, then text comes, then the scroll's event.
  box.scrollTop = -300;
  const landed = Math.round(lines[1]?.getBoundingClientRect().top ?? Number.NaN);
  size.heights = [100, 100, 100, 100, 260];
  keeper.keep();
  expect(Math.round(lines[1]?.getBoundingClientRect().top ?? Number.NaN)).toBe(landed);
});

it("opens at a line when what follows it does not fit, at the end when it does", () => {
  const { box, lines } = scroller([100, 100, 100, 100, 100]);
  const keeper = endBox(box);
  expect(keeper.showAtTop(lines[1] as Element, 10)).toBe(true);
  expect(Math.round(lines[1]?.getBoundingClientRect().top ?? Number.NaN)).toBe(10);
  expect(keeper.following).toBe(false);
  expect(keeper.fromTop).toBe(90);
  keeper.toEnd();
  expect(keeper.showAtTop(lines[4] as Element, 0)).toBe(false);
  expect(box.scrollTop).toBe(0);
  expect(keeper.following).toBe(true);
});

it("a script about to bring a line into view stops following", () => {
  const { box, lines } = scroller([100, 100, 100]);
  const keeper = endBox(box);
  readHere(lines[0] as Element);
  expect(keeper.following).toBe(false);
});

it("a wheel down past the end, or End, goes to the end at once", () => {
  const { box, scrollTo } = scroller([100, 100, 100, 100, 100]);
  const keeper = endBox(box);
  scrollTo(-300);
  // A small step that stops short reads on.
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: 40 }));
  expect(keeper.following).toBe(false);
  // Far enough to pass the end: text streaming in meanwhile cannot leave the view short of it.
  box.dispatchEvent(new WheelEvent("wheel", { deltaY: 290 }));
  expect(box.scrollTop).toBe(0);
  expect(keeper.following).toBe(true);
  scrollTo(-300);
  box.dispatchEvent(new KeyboardEvent("keydown", { key: "End" }));
  expect(box.scrollTop).toBe(0);
});

it("lands on the end when a scroll down stops a few pixels short of it", () => {
  const { box, scrollTo } = scroller([100, 100, 100, 100, 100]);
  const keeper = endBox(box);
  scrollTo(-200);
  expect(keeper.following).toBe(false);
  scrollTo(-10);
  expect(keeper.following).toBe(true);
  expect(box.scrollTop).toBe(0);
  // A small move up from the end stays where the person put it.
  scrollTo(-10);
  expect(box.scrollTop).toBe(-10);
  keeper.destroy();
});
