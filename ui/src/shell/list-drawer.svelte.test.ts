import { afterEach, describe, expect, it, vi } from "vitest";
import { DRAWER_BELOW, listDrawer } from "./list-drawer.svelte";

afterEach(() => {
  vi.unstubAllGlobals();
  listDrawer.close();
});

function windowWidth(width: number) {
  let change: () => void = () => {};
  const query = {
    matches: false,
    addEventListener: (_: string, f: () => void) => (change = f),
    removeEventListener: () => {},
  };
  vi.stubGlobal("matchMedia", (q: string) => {
    query.matches = width <= Number(/max-width: (\d+)px/.exec(q)?.[1]);
    return query;
  });
  return {
    resize(to: number) {
      query.matches = to <= DRAWER_BELOW;
      change();
    },
  };
}

describe("listDrawer", () => {
  it("opens only in a narrow window, and closes when the window grows", () => {
    const win = windowWidth(1280);
    const stop = listDrawer.watch();
    listDrawer.toggle();
    expect([listDrawer.narrow, listDrawer.open]).toEqual([false, false]);
    win.resize(320);
    listDrawer.toggle();
    expect([listDrawer.narrow, listDrawer.open]).toEqual([true, true]);
    win.resize(1280);
    expect(listDrawer.open).toBe(false);
    stop();
  });
});
