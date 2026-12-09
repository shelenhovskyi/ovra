import { describe, expect, it, vi } from "vitest";
import { inStep, restart } from "./keep-turning";

describe("keepTurning", () => {
  it("puts a ring back where the clock says, whatever its start delay", () => {
    expect(inStep(2200, 0)).toBe(0);
    expect(inStep(2500, -300)).toBe(0);
    expect(inStep(2500, 0)).toBe(300);
  });

  it("starts only the turn again, not a plan arc's growing", () => {
    const turn = { animationName: "svelte-x-spin", effect: { getTiming: () => ({ delay: -100 }) } };
    const grow = { transitionProperty: "stroke-dasharray", effect: { getTiming: () => ({ delay: 0 }) } };
    const all = [turn, grow].map((a) =>
      Object.assign(a, { cancel: vi.fn(), play: vi.fn(), currentTime: null as number | null }),
    );
    const node = { getAnimations: () => all } as unknown as Element;
    restart(node, 1500);
    expect(all[0]?.play).toHaveBeenCalled();
    expect(all[0]?.currentTime).toBe(300);
    expect(all[1]?.cancel).not.toHaveBeenCalled();
  });
});
