import { describe, expect, it } from "vitest";
import { Workspace } from "../shell/workspace.svelte";
import { keepScroll, openTask, SheetMemory, sheetKey } from "./memory.svelte";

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

describe("sheet memory", () => {
  it("keys a task by its session and the rest by kind", () => {
    expect(sheetKey({ kind: "task", session: "s1", tab: "review" })).toBe("task:s1");
    expect(sheetKey({ kind: "view", name: "audit" })).toBe("view:audit");
    expect(sheetKey({ kind: "code" })).toBe("code");
  });

  it("opens a task on the tab it had, and keeps tab, hidden board, file and open sheet across a reload", () => {
    const store = memoryStorage();
    const memory = new SheetMemory(store);
    const workspace = new Workspace();
    openTask(workspace, "s1", memory);
    expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "conversation" });
    memory.set("task:s1", { tab: "review", wide: true });
    memory.set("task:s1", { file: "src/a.ts" });
    memory.setOpen("p1", { kind: "task", session: "s1", tab: "review" });
    memory.setScroll("task:s1", "body:review", 120);

    const again = new SheetMemory(store);
    expect(again.of("task:s1")).toEqual({ tab: "review", wide: true, file: "src/a.ts" });
    expect(again.openIn("p1")).toEqual({ kind: "task", session: "s1", tab: "review" });
    // Scroll positions last as long as the window.
    expect(again.scroll("task:s1", "body:review")).toBeUndefined();
    openTask(workspace, "s1", again);
    expect(workspace.place.sheet).toEqual({ kind: "task", session: "s1", tab: "review" });
    again.setOpen("p1", null);
    expect(new SheetMemory(store).openIn("p1")).toBeNull();
  });

  it("keeps the 50 sheets used last", () => {
    const store = memoryStorage();
    const memory = new SheetMemory(store);
    for (let i = 0; i < 52; i++) memory.set(`task:s${i}`, { wide: true });
    memory.set("task:s0", { wide: true });
    const again = new SheetMemory(store);
    expect(again.of("task:s0").wide).toBe(false);
    expect(again.of("task:s2").wide).toBe(true);
    expect(again.of("task:s51").wide).toBe(true);
  });

  it("starts empty when storage is unreadable", () => {
    const store = memoryStorage();
    store.setItem("ovra.sheets", "{not json");
    expect(new SheetMemory(store).of("task:s1")).toEqual({ tab: null, wide: false, file: null });
  });

  it("keeps a scroller's position per name and gives it back on mount", () => {
    const memory = new SheetMemory(memoryStorage());
    const sheet = document.createElement("div");
    sheet.dataset.sheetKey = "task:s1";
    const scroller = document.createElement("div");
    sheet.append(scroller);
    const kept = keepScroll(scroller, "body:conversation", memory);
    scroller.scrollTop = 300;
    scroller.dispatchEvent(new Event("scroll"));
    kept.update?.("body:review");
    expect(memory.scroll("task:s1", "body:conversation")).toBe(300);
    kept.destroy?.();

    const later = document.createElement("div");
    sheet.append(later);
    keepScroll(later, "body:conversation", memory).destroy?.();
    expect(later.scrollTop).toBe(300);
  });
});
