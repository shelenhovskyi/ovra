import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import ScrollMarks from "./ScrollMarks.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

/** An element `height` px tall whose box starts `top` px down the page. */
function placed<T extends HTMLElement>(el: T, top: number, height: number): T {
  el.getBoundingClientRect = () => ({ top, height, bottom: top + height, left: 0, right: 600, width: 600 }) as DOMRect;
  return el;
}

it("ticks the person's messages, what waits and errors on a long conversation, and a press scrolls there", () => {
  let measure = () => {};
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(run: () => void) {
        measure = run;
      }
      observe() {}
      disconnect() {}
    },
  );
  const scroller = placed(document.createElement("div"), 0, 1000);
  Object.defineProperties(scroller, { clientHeight: { value: 1000 }, scrollHeight: { value: 10000, writable: true } });
  const content = scroller.appendChild(document.createElement("ol"));
  const row = (mark: string, top: number, height = 40) => {
    const li = placed(document.createElement("li"), top, height);
    li.dataset.mark = mark;
    content.append(li);
  };
  row("mine", 0);
  row("error", 5000);
  row("waits", 9000);
  // A place for what waits with nothing in it: no tick.
  row("waits", 7000, 0);
  document.body.append(scroller);
  let jumped = 0;
  const app = mount(ScrollMarks, { target: document.body, props: { scroller, content, onjump: () => jumped++ } });
  flushSync();
  measure();
  flushSync();
  const marks = document.querySelector("[data-testid=scroll-marks]");
  expect(marks?.getAttribute("aria-hidden")).toBe("true");
  const ticks = [...(marks?.querySelectorAll<HTMLButtonElement>("button") ?? [])];
  expect(ticks.map((t) => [["mine", "waits", "error"].find((k) => t.classList.contains(k)), t.tabIndex])).toEqual([
    ["mine", -1],
    ["error", -1],
    ["waits", -1],
  ]);
  ticks[1]?.click();
  expect([scroller.scrollTop, jumped]).toEqual([4984, 1]);
  // Three screens or less: no ticks.
  Object.defineProperty(scroller, "scrollHeight", { value: 3000 });
  measure();
  flushSync();
  expect(document.querySelector("[data-testid=scroll-marks]")).toBeNull();
  unmount(app);
});
