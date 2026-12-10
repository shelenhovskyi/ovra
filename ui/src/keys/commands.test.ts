import { afterEach, describe, expect, it } from "vitest";
import { keyBindings } from "./bindings.svelte";
import { defaultKeys, listCommands, registerCommand } from "./commands";

afterEach(() => keyBindings.resetAll());

describe("command registry", () => {
  it("registers, lists by title and unregisters", () => {
    const offB = registerCommand({ id: "t.b", title: "Beta", run: () => {} });
    const offA = registerCommand({ id: "t.a", title: "Alpha", run: () => {} });
    expect(listCommands().map((c) => c.id)).toEqual(["t.a", "t.b"]);
    offA();
    offB();
    expect(listCommands()).toEqual([]);
  });

  it("lists the keys the person chose, and keeps the default apart", () => {
    const off = registerCommand({ id: "t.save", title: "Save", keys: "Mod+S", run: () => {} });
    keyBindings.set("t.save", "Mod+Alt+S", defaultKeys("t.save"));
    expect(listCommands()[0]?.keys).toBe("Mod+Alt+S");
    expect(defaultKeys("t.save")).toBe("Mod+S");
    keyBindings.reset("t.save");
    expect(listCommands()[0]?.keys).toBe("Mod+S");
    off();
  });
});
