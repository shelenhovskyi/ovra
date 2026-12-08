import { afterEach, describe, expect, it, vi } from "vitest";
import { appear, duration, glide, measure, RISE, reveal, rise, scrollBehavior } from "./motion";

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
      expect.objectContaining({ duration: 240, easing: "ease-out" }),
    );
    expect(still.animate).not.toHaveBeenCalled();
    expect(fresh.animate.mock.calls[0]?.[0][0]).toMatchObject({ opacity: 0, transform: `translateY(${RISE}px)` });
    expect(measure(now).get("moved")).toEqual(place(300, 40));
  });

  it("scrolls at once when reduced motion sets the durations to 0", () => {
    tokens({ "--dur-3": "240ms" });
    expect(scrollBehavior()).toBe("smooth");
    tokens({ "--dur-3": "0ms" });
    expect(scrollBehavior()).toBe("auto");
  });

  it("stands still when reduced motion sets the durations to 0", () => {
    tokens({ "--dur-3": "0ms" });
    const moved = node(rect(300, 40));
    expect(glide(new Map([["moved", moved]]), new Map([["moved", place(0, 0)]]))).toBe(0);
    expect(moved.animate).not.toHaveBeenCalled();
  });

  it("fades a thing in, rising when asked, and not under reduced motion", () => {
    tokens({ "--dur-2": "160ms", "--ease-out": "ease-out" });
    const box = node(rect(0, 0));
    appear(box, 4);
    expect(box.animate).toHaveBeenCalledWith(
      [
        { opacity: 0, transform: "translateY(4px)" },
        { opacity: 1, transform: "none" },
      ],
      expect.objectContaining({ duration: 160 }),
    );
    tokens({ "--dur-2": "0ms" });
    const still = node(rect(0, 0));
    appear(still);
    expect(still.animate).not.toHaveBeenCalled();
  });

  it("opens a box that grows from where it was with a mask, and shows one that shrinks at once", () => {
    tokens({ "--dur-3": "240ms", "--ease-out": "ease-out" });
    const side = { top: 50, right: 1000, bottom: 700, left: 700 };
    const half = { top: 50, right: 1000, bottom: 700, left: 300 };
    const over = node(rect(300, 50));
    expect(reveal(over, side, half, "16px")).toBe(true);
    expect(over.animate).toHaveBeenCalledWith(
      [{ clipPath: "inset(0px 0px 0px 400px round 16px)" }, { clipPath: "inset(0px 0px 0px 0px round 16px)" }],
      expect.objectContaining({ duration: 240 }),
    );
    const back = node(rect(700, 50));
    expect(reveal(back, half, side)).toBe(false);
    expect(reveal(back, side, side)).toBe(false);
    expect(back.animate).not.toHaveBeenCalled();
  });

  it("rises in as a transition over --dur-3, at once under reduced motion", () => {
    tokens({ "--dur-3": "240ms" });
    const shown = rise(node(rect(0, 0)), { y: 8 });
    expect(shown.duration).toBe(240);
    // Without Web Animations (jsdom), there is none to play.
    expect(rise(document.createElement("li")).duration).toBe(0);
    expect(shown.css(0, 1)).toBe("opacity: 0; transform: translateY(8px)");
    expect(shown.css(1, 0)).toBe("opacity: 1; transform: translateY(0px)");
    tokens({ "--dur-3": "0ms" });
    expect(rise(node(rect(0, 0))).duration).toBe(0);
  });
});
