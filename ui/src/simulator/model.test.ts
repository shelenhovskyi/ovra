import { describe, expect, it } from "vitest";
import { gesture, onScreen, pressed, shownDevice, showsTab, typed } from "./model";

const status = (over: object) => ({
  available: true,
  touch: true,
  mobile: false,
  xcode_tools: false,
  xcode_tools_on: false,
  devices: [],
  shared: [],
  uses: [],
  elsewhere: [],
  ...over,
});
const iphone = {
  id: "A",
  name: "iPhone 16",
  runtime: "iOS 18.2",
  booted: false,
};

describe("simulator tab", () => {
  it("shows on a Mac for a mobile project or a running simulator", () => {
    expect(showsTab(null)).toBe(false);
    expect(showsTab(status({}))).toBe(false);
    expect(showsTab(status({ mobile: true }))).toBe(true);
    expect(showsTab(status({ devices: [{ ...iphone, booted: true }] }))).toBe(true);
    expect(showsTab(status({ available: false, mobile: true }))).toBe(false);
  });

  it("shows the project's own running simulator first", () => {
    const a = { ...iphone, id: "A", booted: true };
    const b = { ...iphone, id: "B", booted: true };
    expect(shownDevice(status({ devices: [a, b] }))?.device.id).toBe("A");
    expect(shownDevice(status({ devices: [a, b], shared: ["B"] }))?.device.id).toBe("B");
    expect(shownDevice(status({ devices: [iphone] }))).toBe(null);
  });

  it("shows the open task's simulator, then the project's last, and another project's only when nothing else runs", () => {
    const a = { ...iphone, id: "A", booted: true };
    const b = { ...iphone, id: "B", booted: true };
    const c = { ...iphone, id: "C", booted: true };
    const uses = [
      { device: "C", session: "other-task" },
      { device: "B", session: "part" },
    ];
    // The task's part used B; the project used C last.
    expect(shownDevice(status({ devices: [a, b, c], uses, shared: ["A"] }), ["lead", "part"])?.device.id).toBe("B");
    expect(shownDevice(status({ devices: [a, b, c], uses, shared: ["A"] }), ["lead"])?.device.id).toBe("C");
    // Another project's iPad first in the list: the one nobody holds shows (owner's spark iPad, 2026-12-08).
    const elsewhere = [{ device: "A", project: "spark" }];
    expect(shownDevice(status({ devices: [a, b], elsewhere }))).toEqual({ device: b, whose: null });
    expect(shownDevice(status({ devices: [a], elsewhere }))).toEqual({ device: a, whose: "spark" });
  });

  it("turns presses into taps and swipes on the screen", () => {
    const rect = { left: 10, top: 20, width: 200, height: 400 };
    expect(onScreen(rect, { x: 110, y: 420 })).toEqual({ x: 5000, y: 10000 });
    expect(onScreen(rect, { x: 0, y: 900 })).toEqual({ x: 0, y: 10000 });
    expect(gesture(rect, { x: 110, y: 220 }, { x: 113, y: 222 })).toEqual({
      kind: "tap",
      x: 5000,
      y: 5000,
    });
    expect(gesture(rect, { x: 110, y: 320 }, { x: 110, y: 120 })).toEqual({
      kind: "swipe",
      from_x: 5000,
      from_y: 7500,
      to_x: 5000,
      to_y: 2500,
    });
  });

  it("types printable keys and Enter, not shortcuts", () => {
    const key = (key: string, metaKey = false) => typed({ key, metaKey, ctrlKey: false, altKey: false });
    expect(key("a")).toBe("a");
    expect(key("Enter")).toBe("\n");
    expect(key("Shift")).toBe(null);
    expect(key("c", true)).toBe(null);
  });

  it("passes on editing keys as keys", () => {
    const key = (key: string, metaKey = false, code = "") =>
      pressed({ key, code, metaKey, ctrlKey: false, altKey: false });
    expect(key("Backspace")).toBe("backspace");
    expect(key("ArrowLeft")).toBe("left");
    expect(key("a", true, "KeyA")).toBe("select_all");
    // Command-A on a Cyrillic layout.
    expect(key("\u0444", true, "KeyA")).toBe("select_all");
    expect(key("a", false, "KeyA")).toBe(null);
    // Tab leaves the screen.
    expect(key("Tab")).toBe(null);
    expect(key("Enter")).toBe(null);
  });
});
