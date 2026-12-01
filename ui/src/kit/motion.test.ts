import { afterEach, describe, expect, it, vi } from "vitest";
import { afterPaint, duration, glide, measure, morph } from "./motion";

const rect = (left: number, top: number) => ({ left, top }) as DOMRect;
const place = (left: number, top: number) => ({ left, top, x: left, y: top });

type Moving = HTMLElement & { animate: ReturnType<typeof vi.fn> };

function node(at: DOMRect): Moving {
  const element = document.createElement("div");
  element.getBoundingClientRect = () => at;
  element.getAnimations = () => [];
  return Object.assign(element, { animate: vi.fn() }) as unknown as Moving;
}

function tokens(values: Record<string, string>): void {
  for (const [name, value] of Object.entries(values)) document.documentElement.style.setProperty(name, value);
}

afterEach(() => {
  document.documentElement.removeAttribute("style");
});

describe("motion", () => {
  it("reads duration tokens in milliseconds", () => {
    tokens({ "--dur-3": "240ms", "--dur-4": "0.32s" });
    expect(duration("--dur-3")).toBe(240);
    expect(duration("--dur-4")).toBe(320);
    expect(duration("--missing")).toBe(0);
  });

  it("glides moved elements from where they were, raises new ones and leaves the rest", () => {
    tokens({ "--dur-3": "240ms", "--dur-4": "320ms", "--ease-out": "ease-out" });
    const moved = node(rect(300, 40));
    const still = node(rect(0, 0));
    const fresh = node(rect(0, 100));
    const before = new Map([
      ["moved", place(0, 200)],
      ["still", place(0, 0)],
    ]);
    const now = new Map([
      ["moved", moved],
      ["still", still],
      ["fresh", fresh],
    ]);
    expect(glide(now, before)).toBe(2);
    expect(moved.animate).toHaveBeenCalledWith(
      [{ transform: "translate(-300px, 160px)" }, { transform: "none" }],
      expect.objectContaining({ duration: 320, easing: "ease-out" }),
    );
    expect(still.animate).not.toHaveBeenCalled();
    expect(fresh.animate.mock.calls[0]?.[0][0]).toMatchObject({ opacity: 0 });
    expect(measure(now).get("moved")).toEqual(place(300, 40));
  });

  it("stands still when reduced motion sets the durations to 0", () => {
    tokens({ "--dur-4": "0ms" });
    const moved = node(rect(300, 40));
    expect(glide(new Map([["moved", moved]]), new Map([["moved", place(0, 0)]]))).toBe(0);
    expect(moved.animate).not.toHaveBeenCalled();
  });

  it("morphs through a view transition only where there is one and motion is on", () => {
    const change = vi.fn();
    morph(change);
    expect(change).toHaveBeenCalledOnce();
    const start = vi.fn((update: () => Promise<void>) => update());
    Object.assign(document, { startViewTransition: start });
    tokens({ "--dur-3": "240ms" });
    morph(change);
    expect(start).toHaveBeenCalledOnce();
    expect(change).toHaveBeenCalledTimes(2);
    delete (document as { startViewTransition?: unknown }).startViewTransition;
  });

  it("runs after the next drawn frame, or at once where nothing paints", async () => {
    const then = vi.fn();
    try {
      vi.stubGlobal("requestAnimationFrame", undefined);
      afterPaint(then);
      expect(then).toHaveBeenCalledOnce();
      const frames: FrameRequestCallback[] = [];
      vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => frames.push(frame));
      afterPaint(then);
      expect(then).toHaveBeenCalledOnce();
      frames[0]?.(0);
      expect(then).toHaveBeenCalledOnce();
      await vi.waitFor(() => expect(then).toHaveBeenCalledTimes(2));
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
