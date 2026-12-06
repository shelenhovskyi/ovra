import { describe, expect, it } from "vitest";
import { SWIPE_DISTANCE, Swipe, type View, ViewHistory } from "./view-history";

const at = (selected: string, side: View["side"] = null): View => ({ project: "p", selected, sheet: null, side });

describe("ViewHistory", () => {
  it("goes back and forward, and a new place drops the ones ahead", () => {
    const history = new ViewHistory();
    history.visit(at("coordinator"));
    history.visit(at("s1"));
    history.visit(at("s1"));
    history.visit(at("s2"));
    expect(history.go("back")?.selected).toBe("s1");
    expect(history.go("back")?.selected).toBe("coordinator");
    expect(history.go("back")).toBeNull();
    expect(history.go("forward")?.selected).toBe("s1");
    history.visit(at("s3"));
    expect(history.can("forward")).toBe(false);
    expect(history.go("back")?.selected).toBe("s1");
  });

  it("passes over places that cannot be shown any more", () => {
    const history = new ViewHistory();
    for (const s of ["coordinator", "gone", "s2"]) history.visit(at(s));
    const shows = (view: View) => view.selected !== "gone";
    expect(history.can("back", shows)).toBe(true);
    expect(history.go("back", shows)?.selected).toBe("coordinator");
    expect(history.go("forward", shows)?.selected).toBe("s2");
  });

  it("keeps the newest places", () => {
    const history = new ViewHistory(3);
    for (const s of ["a", "b", "c", "d"]) history.visit(at(s));
    expect(history.go("back")?.selected).toBe("c");
    expect(history.go("back")?.selected).toBe("b");
    expect(history.go("back")).toBeNull();
  });
});

/** A gesture of `steps` wheel events 10 ms apart, from `start` ms. */
function gesture(swipe: Swipe, dx: number, dy: number, steps: number, start = 0, natural?: boolean, scrolls = false) {
  const results = [];
  for (let i = 0; i < steps; i++) {
    const event = {
      deltaX: dx,
      deltaY: dy,
      deltaMode: 0,
      ctrlKey: false,
      shiftKey: false,
      timeStamp: start + i * 10,
      webkitDirectionInvertedFromDevice: natural,
    };
    results.push(swipe.wheel(event, () => scrolls));
  }
  return results;
}

describe("Swipe", () => {
  const steps = Math.ceil(SWIPE_DISTANCE / 20) + 1;

  it("goes back once when the fingers move right with natural scrolling, eating the momentum", () => {
    const swipe = new Swipe();
    const results = gesture(swipe, -20, 1, steps + 10);
    expect(results.filter((r) => r.go)).toEqual([{ go: "back", ours: true }]);
    expect(results.at(-1)).toEqual({ go: null, ours: true });
    // After a rest, a new gesture: fingers left go forward.
    expect(gesture(swipe, 20, 0, steps, 10_000).some((r) => r.go === "forward")).toBe(true);
  });

  it("follows the fingers when scrolling is not natural", () => {
    expect(gesture(new Swipe(), 20, 0, steps, 0, false).some((r) => r.go === "back")).toBe(true);
  });

  it("leaves up-and-down scrolls and what scrolls sideways alone", () => {
    expect(gesture(new Swipe(), 8, -30, steps * 2).every((r) => !r.go && !r.ours)).toBe(true);
    expect(gesture(new Swipe(), -20, 0, steps * 2, 0, true, true).every((r) => !r.go && !r.ours)).toBe(true);
  });

  it("shows how far a swipe is", () => {
    const swipe = new Swipe();
    gesture(swipe, -20, 0, 3);
    expect(swipe.progress).toEqual({ direction: "back", amount: 60 / SWIPE_DISTANCE });
  });
});
