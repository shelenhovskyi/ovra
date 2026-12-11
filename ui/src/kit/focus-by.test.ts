import { afterEach, describe, expect, it } from "vitest";
import { trackTabFocus } from "./focus-by";

describe("trackTabFocus", () => {
  let undo: (() => void) | null = null;
  afterEach(() => {
    undo?.();
    document.body.replaceChildren();
  });

  function setup(): [HTMLElement, HTMLElement] {
    undo = trackTabFocus(document);
    const a = document.createElement("button");
    const b = document.createElement("div");
    b.tabIndex = 0;
    document.body.append(a, b);
    return [a, b];
  }
  const marked = () => document.documentElement.hasAttribute("data-focus-tab");
  const key = (code: string) => document.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true }));

  it("marks the root when the Tab key moved the focus", () => {
    const [, region] = setup();
    key("Tab");
    region.focus();
    expect(marked()).toBe(true);
  });

  it("leaves it unmarked for a focus by program after another key", () => {
    const [button, region] = setup();
    key("Tab");
    button.focus();
    // Esc closes a menu, which hands the focus back by program.
    key("Escape");
    region.focus();
    expect(marked()).toBe(false);
  });

  it("does not count one Tab for a later move by program", () => {
    const [button, region] = setup();
    key("Tab");
    button.focus();
    region.focus();
    expect(marked()).toBe(false);
  });

  it("clears on a pointer press", () => {
    const [, region] = setup();
    key("Tab");
    document.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true }));
    region.focus();
    expect(marked()).toBe(false);
  });
});
