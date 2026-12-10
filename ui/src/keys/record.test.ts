import { describe, expect, it } from "vitest";
import { keptKeys, rebindable, recordedKeys, sameKeys } from "./record";

const press = (init: Partial<KeyboardEvent>) =>
  ({ key: "", code: "", ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...init }) as KeyboardEvent;

describe("recorded keys", () => {
  it("names the keys pressed, by the physical key on a Ukrainian layout", () => {
    expect(recordedKeys(press({ key: "k", code: "KeyK", metaKey: true, shiftKey: true }), true)).toBe("Mod+Shift+K");
    expect(recordedKeys(press({ key: "\u043b", code: "KeyK", ctrlKey: true }), false)).toBe("Mod+K");
    expect(recordedKeys(press({ key: "\u0431", code: "Comma", metaKey: true }), true)).toBe("Mod+,");
    expect(recordedKeys(press({ key: "`", code: "Backquote", ctrlKey: true }), true)).toBe("Ctrl+`");
    expect(recordedKeys(press({ key: "ArrowLeft", code: "ArrowLeft", altKey: true }), false)).toBe("Alt+ArrowLeft");
    expect(recordedKeys(press({ key: "F5", code: "F5" }), false)).toBe("F5");
  });

  it("waits while only modifiers are down and refuses keys that would take typing", () => {
    expect(recordedKeys(press({ key: "Shift", code: "ShiftLeft", shiftKey: true }), false)).toBeNull();
    expect(recordedKeys(press({ key: "K", code: "KeyK", shiftKey: true }), false)).toBeNull();
    expect(recordedKeys(press({ key: " ", code: "Space", ctrlKey: true }), false)).toBeNull();
    // The Windows key is the system's.
    expect(recordedKeys(press({ key: "k", code: "KeyK", metaKey: true }), false)).toBeNull();
  });

  it("compares keys however they are written and keeps editing keys and chords", () => {
    expect(sameKeys("Alt+Mod+E", "Mod+Alt+E", true)).toBe(true);
    expect(sameKeys("Mod+E", "Ctrl+E", false)).toBe(true);
    expect(sameKeys("Mod+E", "Ctrl+E", true)).toBe(false);
    expect(keptKeys("Mod+C", true)).toBe(true);
    expect(rebindable("Mod+K Mod+I", true)).toBe(false);
    expect(rebindable("Mod+Shift+Z", false)).toBe(false);
    expect(rebindable("Mod+S", false)).toBe(true);
  });
});
