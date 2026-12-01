import { describe, expect, it } from "vitest";
import { formatShortcut, liveKeys, matchesShortcut, parseShortcut } from "./shortcut";

const press = (key: string, code: string, mods: Partial<Record<"ctrl" | "meta" | "alt" | "shift", boolean>> = {}) => ({
  key,
  code,
  ctrlKey: mods.ctrl ?? false,
  metaKey: mods.meta ?? false,
  altKey: mods.alt ?? false,
  shiftKey: mods.shift ?? false,
});

describe("shortcuts", () => {
  it("maps Mod to Cmd on Apple keyboards and to Ctrl elsewhere", () => {
    expect(parseShortcut("Mod+Shift+P", true)).toEqual({ key: "p", ctrl: false, meta: true, alt: false, shift: true });
    expect(parseShortcut("Mod+Shift+P", false)).toEqual({ key: "p", ctrl: true, meta: false, alt: false, shift: true });
  });

  it("rejects unknown modifiers and empty keys", () => {
    expect(parseShortcut("Hyper+P", false)).toBeNull();
    expect(parseShortcut("Mod+", false)).toBeNull();
  });

  it("matches exact modifiers only", () => {
    const shortcut = parseShortcut("Mod+Shift+P", false);
    if (!shortcut) throw new Error("parse failed");
    expect(matchesShortcut(press("P", "KeyP", { ctrl: true, shift: true }), shortcut)).toBe(true);
    expect(matchesShortcut(press("p", "KeyP", { ctrl: true }), shortcut)).toBe(false);
    expect(matchesShortcut(press("P", "KeyP", { ctrl: true, shift: true, alt: true }), shortcut)).toBe(false);
  });

  it("falls back to the physical key on non-Latin layouts and named keys stay named", () => {
    const mod = parseShortcut("Mod+P", false);
    const f1 = parseShortcut("F1", false);
    if (!mod || !f1) throw new Error("parse failed");
    expect(matchesShortcut(press("\u0437", "KeyP", { ctrl: true }), mod)).toBe(true);
    expect(matchesShortcut(press("F1", "F1"), f1)).toBe(true);
  });

  it("matches shifted punctuation by its physical key", () => {
    const shortcut = parseShortcut("Ctrl+Shift+`", false);
    if (!shortcut) throw new Error("parse failed");
    expect(matchesShortcut(press("~", "Backquote", { ctrl: true, shift: true }), shortcut)).toBe(true);
    expect(matchesShortcut(press("~", "Backquote", { ctrl: true }), shortcut)).toBe(false);
  });

  it("formats labels per keyboard", () => {
    expect(formatShortcut("Mod+Shift+P", true)).toBe("⇧⌘P");
    expect(formatShortcut("Mod+Shift+P", false)).toBe("Ctrl+Shift+P");
    expect(formatShortcut("Alt+F1", false)).toBe("Alt+F1");
    expect(formatShortcut("Alt+ArrowLeft", false)).toBe("Alt+Left");
    expect(formatShortcut("Ctrl+Shift+-", true)).toBe("⌃⇧-");
    expect(formatShortcut("Mod+K Mod+I", false)).toBe("Ctrl+K Ctrl+I");
    expect(formatShortcut("Mod+K Mod+I", true)).toBe("⌘K ⌘I");
    // A chord never matches a single keydown.
    expect(parseShortcut("Mod+K Mod+I", false)).toBeNull();
  });

  it("swaps shortcuts a browser keeps for browser-safe ones, only in a browser tab", () => {
    expect(liveKeys("Mod+W", true)).toBe("Alt+W");
    expect(liveKeys("Ctrl+Tab", true)).toBe("Alt+]");
    expect(liveKeys("Ctrl+Shift+Tab", true)).toBe("Alt+[");
    expect(liveKeys("Mod+P", true)).toBe("Alt+P");
    expect(liveKeys("Mod+Shift+R", true)).toBe("Alt+Shift+R");
    expect(liveKeys("Ctrl+Shift+G", true)).toBe("Alt+Shift+G");
    expect(liveKeys("Mod+N", true)).toBe("Alt+N");
    expect(liveKeys("Mod+J", true)).toBe("Alt+J");
    expect(liveKeys("Mod+H", true)).toBe("Mod+Alt+F");
    expect(liveKeys("Mod+S", true)).toBe("Mod+S");
    expect(liveKeys("Mod+W", false)).toBe("Mod+W");
  });

  it("matches punctuation by physical key when Alt changes the character", () => {
    const next = parseShortcut("Alt+]", true);
    if (!next) throw new Error("parse failed");
    // Option+] on a Mac keyboard types a quote mark.
    expect(matchesShortcut(press("\u2018", "BracketRight", { alt: true }), next)).toBe(true);
    expect(formatShortcut("Alt+]", true)).toBe("\u2325]");
    expect(formatShortcut("Alt+]", false)).toBe("Alt+]");
  });

  it("matches punctuation by physical key when the layout types other ASCII there", () => {
    const toggle = parseShortcut("Ctrl+`", false);
    const slash = parseShortcut("Mod+/", false);
    const letter = parseShortcut("Mod+M", false);
    if (!toggle || !slash || !letter) throw new Error("parse failed");
    // Ukrainian: Backquote types an apostrophe. Russian: Slash types a full stop.
    expect(matchesShortcut(press("'", "Backquote", { ctrl: true }), toggle)).toBe(true);
    expect(matchesShortcut(press(".", "Slash", { ctrl: true }), slash)).toBe(true);
    // A Latin letter on a punctuation key (AZERTY's M on Semicolon) stays a letter.
    expect(matchesShortcut(press("m", "Semicolon", { ctrl: true }), letter)).toBe(true);
  });
});
