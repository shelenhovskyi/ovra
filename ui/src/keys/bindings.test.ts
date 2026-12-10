import { describe, expect, it } from "vitest";
import { KeyBindings } from "./bindings.svelte";

function memory(initial: string | null = null) {
  const data = new Map<string, string>();
  if (initial !== null) data.set("ovra.keys.prefs", initial);
  return { data, getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => void data.set(k, v) };
}

describe("key bindings", () => {
  it("keeps the person's keys across a restart and forgets the default ones", () => {
    const store = memory();
    const keys = new KeyBindings(store);
    expect(keys.changed).toBe(false);
    keys.set("editor.save", "Mod+Alt+S", "Mod+S");
    keys.set("tree.focus", "Mod+Shift+E", "Mod+Shift+E");
    expect(keys.changed).toBe(true);
    const again = new KeyBindings(store);
    expect(again.get("editor.save")).toBe("Mod+Alt+S");
    expect(again.get("tree.focus")).toBeUndefined();
    again.resetAll();
    expect(new KeyBindings(store).changed).toBe(false);
  });

  it("starts from the defaults when the stored keys are unreadable", () => {
    expect(new KeyBindings(memory("{oops")).changed).toBe(false);
    expect(new KeyBindings(memory('{"a": 3}')).get("a")).toBeUndefined();
  });
});
