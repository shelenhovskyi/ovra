import { afterEach, describe, expect, it } from "vitest";
import { inside } from "./inside";

/** A popover `width` wide at `left` in an island from 300 to 700 that clips, in a 1000 px window. */
function placed(left: number, width: number): HTMLElement {
  const island = document.createElement("div");
  island.style.overflow = "clip";
  island.getBoundingClientRect = () => ({ left: 300, right: 700 }) as DOMRect;
  const node = document.createElement("div");
  node.getBoundingClientRect = () => {
    const max = Number.parseFloat(node.style.maxWidth) || Number.POSITIVE_INFINITY;
    const w = Math.min(width, max);
    return { left, right: left + w, width: w } as DOMRect;
  };
  island.append(node);
  document.body.append(island);
  return node;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("inside", () => {
  it("moves a popover cut at its island's left edge back in", () => {
    const node = placed(200, 300);
    inside(node)();
    expect(node.style.translate).toBe("108px");
    expect(node.style.maxWidth).toBe("");
  });

  it("moves one that runs past the right edge back in", () => {
    const node = placed(500, 300);
    inside(node)();
    expect(node.style.translate).toBe("-108px");
  });

  it("narrows one wider than its island and leaves one that fits", () => {
    const wide = placed(100, 600);
    inside(wide)();
    expect(wide.style.maxWidth).toBe("384px");
    expect(wide.style.translate).toBe("208px");
    const fits = placed(320, 200);
    inside(fits)();
    expect(fits.style.translate).toBe("");
  });
});
