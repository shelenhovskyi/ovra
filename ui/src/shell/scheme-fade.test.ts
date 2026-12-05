import { afterEach, describe, expect, it, vi } from "vitest";
import { FADE_MS, fadeSchemeChanges } from "./scheme-fade";

afterEach(() => vi.useRealTimers());

describe("fadeSchemeChanges", () => {
  it("marks the window for a short fade when the system turns light or dark", () => {
    vi.useFakeTimers();
    let change: () => void = () => {};
    vi.stubGlobal("matchMedia", () => ({
      addEventListener: (_: string, f: () => void) => {
        change = f;
      },
      removeEventListener: () => {},
    }));
    const root = document.createElement("div");
    const stop = fadeSchemeChanges(root);
    expect(root.dataset.schemeFade).toBeUndefined();
    change();
    expect(root.dataset.schemeFade).toBe("");
    vi.advanceTimersByTime(FADE_MS + 50);
    expect(root.dataset.schemeFade).toBeUndefined();
    stop();
    vi.unstubAllGlobals();
  });
});
