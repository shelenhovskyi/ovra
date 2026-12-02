import { afterEach, expect, it } from "vitest";
import { listCommands } from "../keys/commands";
import { registerZoomCommands, windowZoom, zoomLabel } from "./zoom.svelte";

afterEach(() => {
  windowZoom.level = 1;
  localStorage.clear();
});

it("steps the window's size through the offered sizes, keeps it and ignores sizes not offered", () => {
  windowZoom.step(1);
  windowZoom.step(1);
  expect(windowZoom.level).toBe(1.25);
  expect(localStorage.getItem("ovra.window.zoom")).toBe("1.25");
  expect(zoomLabel(windowZoom.level)).toBe("125%");
  windowZoom.level = 3;
  expect(windowZoom.level).toBe(1.25);
  for (let i = 0; i < 9; i++) windowZoom.step(1);
  expect(windowZoom.level).toBe(2);
  for (let i = 0; i < 9; i++) windowZoom.step(-1);
  expect(windowZoom.level).toBe(0.9);
  windowZoom.step(0);
  expect(windowZoom.level).toBe(1);
  // The default size keeps nothing.
  expect(localStorage.getItem("ovra.window.zoom")).toBeNull();
});

it("takes Mod+= and its kin only where the app zooms the window: a browser tab keeps its own", () => {
  const ids = () => listCommands().filter((c) => c.id.startsWith("window.zoom"));
  registerZoomCommands(false)();
  expect(ids()).toEqual([]);
  const off = registerZoomCommands(true);
  expect(Object.fromEntries(ids().map((c) => [c.id, c.keys]))).toEqual({
    "window.zoom_in": "Mod+=",
    "window.zoom_out": "Mod+-",
    "window.zoom_reset": "Mod+0",
  });
  void ids()
    .find((c) => c.id === "window.zoom_in")
    ?.run();
  expect(windowZoom.level).toBe(1.1);
  off();
  expect(ids()).toEqual([]);
});
