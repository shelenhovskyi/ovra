import { describe, expect, it } from "vitest";
import { listCommands } from "../keys/commands";
import { chooseShell, registerShellSwitch, whichShell } from "./which";

function memoryStorage(): Storage {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    clear: () => items.clear(),
    getItem: (key) => items.get(key) ?? null,
    key: (index) => [...items.keys()][index] ?? null,
    removeItem: (key) => void items.delete(key),
    setItem: (key, value) => void items.set(key, value),
  };
}

describe("which window", () => {
  it("is the new one until another is chosen, and back", () => {
    const store = memoryStorage();
    expect(whichShell(store)).toBe("new");
    chooseShell("classic", store);
    expect(whichShell(store)).toBe("classic");
    chooseShell("board", store);
    expect(whichShell(store)).toBe("board");
    chooseShell("new", store);
    expect(whichShell(store)).toBe("new");
    expect(store.length).toBe(0);
  });

  it("is the new one when storage fails", () => {
    const broken = {
      getItem: () => {
        throw new Error("blocked");
      },
    } as unknown as Storage;
    expect(whichShell(broken)).toBe("new");
  });

  it("offers the other window in the palette and reloads into it", () => {
    let reloads = 0;
    chooseShell("classic");
    const off = registerShellSwitch("classic", () => reloads++);
    const command = listCommands().find((c) => c.id === "view.switch_window");
    expect(command?.title).toBe("Use the new window (preview)");
    void command?.run();
    expect(reloads).toBe(1);
    expect(whichShell()).toBe("new");
    off();
    // From the new window, and from the board kept for its checks, the way back is the classic one.
    const back = registerShellSwitch("board", () => reloads++);
    expect(listCommands().find((c) => c.id === "view.switch_window")?.title).toBe("Use the classic window");
    back();
    chooseShell("new");
  });
});
