import { describe, expect, it, vi } from "vitest";
import { inStep, keepTurning, RESTART_EVERY_MS, restart } from "./keep-turning";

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

describe("keepTurning in a page", () => {
  function ring(): { node: Element; play: ReturnType<typeof vi.fn> } {
    const play = vi.fn();
    const spin = {
      animationName: "svelte-x-spin",
      effect: { getTiming: () => ({ delay: 0 }) },
      cancel: vi.fn(),
      play,
      currentTime: null as number | null,
    };
    const node = document.createElement("span");
    Object.assign(node, { getAnimations: () => [spin] });
    return { node, play };
  }

  function setUp(): () => void {
    vi.useFakeTimers();
    vi.stubGlobal(
      "IntersectionObserver",
      class {
        observe(): void {}
        unobserve(): void {}
        disconnect(): void {}
      },
    );
    return () => {
      vi.unstubAllGlobals();
      vi.useRealTimers();
    };
  }

  it("starts a ring that never left the view again now and then (the upper task line, 2026-12-10)", () => {
    const done = setUp();
    const { node, play } = ring();
    const stop = keepTurning(node);
    vi.advanceTimersByTime(RESTART_EVERY_MS + 20);
    expect(play).toHaveBeenCalledTimes(1);
    stop();
    vi.advanceTimersByTime(RESTART_EVERY_MS * 2);
    expect(play).toHaveBeenCalledTimes(1);
    done();
  });

  it("starts the rings again when another animation ends, once for a frame, not for a ring's own turn", () => {
    const done = setUp();
    const { node, play } = ring();
    const stop = keepTurning(node);
    const end = (name: string) =>
      document.body.dispatchEvent(Object.assign(new Event("animationend", { bubbles: true }), { animationName: name }));
    end("svelte-1-spin");
    vi.advanceTimersByTime(20);
    expect(play).not.toHaveBeenCalled();
    end("svelte-2-rise");
    end("svelte-3-rise");
    vi.advanceTimersByTime(20);
    expect(play).toHaveBeenCalledTimes(1);
    stop();
    done();
  });
});
