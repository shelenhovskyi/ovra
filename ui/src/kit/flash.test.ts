import { afterAll, afterEach, expect, it, vi } from "vitest";
import { FLASH_MS, flash } from "./flash";

type Run = { frames: Keyframe[]; options: KeyframeAnimationOptions; end: () => void };
let runs: Run[] = [];

function panel(): HTMLElement {
  const el = document.body.appendChild(document.createElement("div"));
  return el;
}

// Files share one document: the stand-in goes when the file ends.
const animate = HTMLElement.prototype.animate;
afterAll(() => {
  HTMLElement.prototype.animate = animate;
});
// jsdom has no animate(): record each run and let the test finish it.
HTMLElement.prototype.animate = vi.fn((frames: Keyframe[], options: KeyframeAnimationOptions) => {
  const run: Run = { frames, options, end: () => {} };
  runs.push(run);
  return {
    addEventListener(kind: string, fn: () => void) {
      if (kind === "finish") run.end = fn;
    },
  } as unknown as Animation;
}) as unknown as HTMLElement["animate"];

afterEach(() => {
  runs = [];
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

it("lays one calm wash over the panel's content and takes it away after, the panel as it was", () => {
  const el = panel();
  el.append(document.createElement("p"));
  flash(el);
  flash(el);
  // A second press starts the wash again instead of stacking a second.
  expect(el.querySelectorAll("[data-flash]")).toHaveLength(1);
  const wash = el.lastElementChild as HTMLElement;
  expect([wash.dataset.flash, wash.style.position, wash.style.pointerEvents, el.style.position]).toEqual([
    "",
    "absolute",
    "none",
    "relative",
  ]);
  const last = runs.at(-1) as Run;
  expect(last.options.duration).toBe(FLASH_MS);
  // It holds before it fades.
  expect(last.frames.map((f) => f.opacity)).toEqual([0, 1, 1, 0]);
  last.end();
  expect(el.querySelector("[data-flash]")).toBeNull();
  expect(el.style.position).toBe("");
});

it("with less motion shows for the same time and goes without fading", () => {
  vi.stubGlobal("matchMedia", (q: string) => ({ matches: q.includes("reduce") }));
  flash(panel());
  const run = runs[0] as Run;
  expect([run.options.duration, run.options.easing, run.frames.length]).toEqual([FLASH_MS, "steps(1, end)", 2]);
});

it("does nothing without a panel", () => {
  flash(null);
  expect(runs).toEqual([]);
});
