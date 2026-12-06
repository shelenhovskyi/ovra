import { afterEach, describe, expect, it, vi } from "vitest";
import { FADE_MS, fadeSchemeChanges } from "./scheme-fade";

afterEach(() => vi.useRealTimers());

describe("fadeSchemeChanges", () => {
  it("marks the window for a short fade when its look changes", () => {
    vi.useFakeTimers();
    let change: () => void = () => {};
    const root = document.createElement("div");
    const stop = fadeSchemeChanges(root, (f) => {
      change = f;
      return () => {};
    });
    expect(root.dataset.schemeFade).toBeUndefined();
    change();
    expect(root.dataset.schemeFade).toBe("");
    vi.advanceTimersByTime(FADE_MS + 50);
    expect(root.dataset.schemeFade).toBeUndefined();
    stop();
  });
});
