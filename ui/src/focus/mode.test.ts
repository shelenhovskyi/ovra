import { afterEach, describe, expect, it } from "vitest";
import { FocusMode, focusMode, leaveFocus } from "./mode.svelte";

afterEach(() => localStorage.clear());

describe("the Tasks or Code view", () => {
  it("starts in Tasks and is remembered in this browser", () => {
    localStorage.clear();
    expect(new FocusMode().on).toBe(true);
    const mode = new FocusMode();
    mode.set(true);
    expect(localStorage.getItem("ovra.view")).toBe("tasks");
    expect(new FocusMode().on).toBe(true);
    mode.toggle();
    expect(localStorage.getItem("ovra.view")).toBe("code");
    expect(new FocusMode().on).toBe(false);
  });

  it("starts in Tasks for someone who had Focus on, and drops Focus's key", () => {
    localStorage.setItem("ovra.focus", "1");
    const mode = new FocusMode();
    expect(mode.on).toBe(true);
    mode.set(true);
    expect(localStorage.getItem("ovra.focus")).toBeNull();
  });

  it("switches to Code for a command that shows a panel Tasks hides", () => {
    focusMode.set(true);
    leaveFocus();
    expect(focusMode.on).toBe(false);
    leaveFocus();
    expect(focusMode.on).toBe(false);
  });
});
