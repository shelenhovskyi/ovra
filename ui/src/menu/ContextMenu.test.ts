import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { registerCommand } from "../keys/commands";
import ContextMenu from "./ContextMenu.svelte";
import {
  clampToViewport,
  closeContextMenu,
  commandItem,
  isMenuKey,
  keepsNativeMenu,
  openContextMenu,
} from "./context-menu.svelte";

let app: Record<string, unknown>;
let origin: HTMLButtonElement;

beforeEach(() => {
  origin = document.body.appendChild(document.createElement("button"));
  app = mount(ContextMenu, { target: document.body });
});

afterEach(() => {
  closeContextMenu(false);
  unmount(app);
  document.body.replaceChildren();
});

const items = () => [...document.querySelectorAll<HTMLButtonElement>("[role=menuitem]")];
const press = (code: string) =>
  document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code, bubbles: true }));

describe("ContextMenu", () => {
  it("marks check items and keeps the web view's own menu only in text fields and over selected text", () => {
    openContextMenu({ x: 0, y: 0 }, [
      { label: "Files", checked: true, run: vi.fn() },
      { label: "Logs", checked: false, run: vi.fn() },
    ]);
    flushSync();
    const checks = [...document.querySelectorAll("[role=menuitemcheckbox]")];
    expect(checks.map((c) => c.getAttribute("aria-checked"))).toEqual(["true", "false"]);
    expect(document.activeElement).toBe(checks[0]);
    // One of a set: radio items, the chosen one marked, reached by the arrows like the rest.
    openContextMenu({ x: 0, y: 0 }, [
      { label: "Beside", radio: true, checked: false, run: vi.fn() },
      { label: "Middle", radio: true, checked: true, run: vi.fn() },
    ]);
    flushSync();
    const radios = [...document.querySelectorAll("[role=menuitemradio]")];
    expect(radios.map((r) => [r.getAttribute("aria-checked"), r.textContent?.trim()])).toEqual([
      ["false", "Beside"],
      ["true", "✓Middle"],
    ]);
    expect(document.activeElement).toBe(radios[0]);
    press("ArrowDown");
    expect(document.activeElement).toBe(radios[1]);

    const field = document.body.appendChild(document.createElement("textarea"));
    expect(keepsNativeMenu(origin, "", false)).toBe(false);
    expect(keepsNativeMenu(field, "", false)).toBe(true);
    expect(keepsNativeMenu(origin, "some words", false)).toBe(true);
    expect(keepsNativeMenu(origin, "", true)).toBe(true);
    closeContextMenu(false);
    flushSync();
    const unanswered = new MouseEvent("contextmenu", {
      bubbles: true,
      cancelable: true,
    });
    origin.dispatchEvent(unanswered);
    // jsdom is a browser tab: its menu stays.
    expect(unanswered.defaultPrevented).toBe(false);
  });

  it("shows items between tidy separators, moves with keys, runs one and gives focus back", () => {
    const copy = vi.fn();
    const paste = vi.fn();
    openContextMenu({ x: 10, y: 20, returnFocus: origin }, [
      "separator",
      { label: "Copy", keys: "Ctrl+C", run: copy },
      "separator",
      false,
      commandItem("test.missing"),
      "separator",
      { label: "Paste", run: paste, disabled: true },
      { label: "Select all", run: vi.fn() },
      "separator",
    ]);
    flushSync();
    expect(document.querySelector("[role=menu]")?.querySelectorAll("[role=separator]")).toHaveLength(1);
    expect(items().map((item) => item.textContent?.trim())).toEqual(["Copy Ctrl+C", "Paste", "Select all"]);
    expect(document.activeElement).toBe(items()[0]);
    press("ArrowDown");
    expect(document.activeElement).toBe(items()[1]);
    press("KeyS");
    expect(document.activeElement).toBe(items()[2]);

    items()[1]?.click();
    expect(paste).not.toHaveBeenCalled();
    items()[0]?.click();
    flushSync();
    expect(copy).toHaveBeenCalledOnce();
    expect(document.querySelector("[role=menu]")).toBeNull();
    expect(document.activeElement).toBe(origin);
  });

  it("shows and runs an item's alt variant while Alt is held", () => {
    const full = vi.fn();
    const relative = vi.fn();
    const entry = { label: "Copy path", run: full, alt: { label: "Copy relative path", run: relative } };
    const alt = (type: string, altKey: boolean) =>
      document.activeElement?.dispatchEvent(new KeyboardEvent(type, { code: "AltLeft", altKey, bubbles: true }));
    openContextMenu({ x: 0, y: 0 }, [entry]);
    flushSync();
    expect(items()[0]?.textContent?.trim()).toBe("Copy path");
    alt("keydown", true);
    flushSync();
    expect(items()[0]?.textContent?.trim()).toBe("Copy relative path");
    alt("keyup", false);
    flushSync();
    expect(items()[0]?.textContent?.trim()).toBe("Copy path");
    items()[0]?.dispatchEvent(new MouseEvent("click", { altKey: true, bubbles: true }));
    flushSync();
    expect(relative).toHaveBeenCalledOnce();
    expect(full).not.toHaveBeenCalled();

    openContextMenu({ x: 0, y: 0 }, [entry]);
    flushSync();
    items()[0]?.click();
    expect(full).toHaveBeenCalledOnce();
  });

  it("keeps selected words selected while the menu opens and closes, as WebKit would clear them", () => {
    const words = document.body.appendChild(document.createElement("p"));
    words.textContent = "Selected words";
    // WebKit clears the selection when focus moves to an element outside it.
    const clear = () => document.getSelection()?.removeAllRanges();
    origin.focus();
    document.addEventListener("focusin", clear);
    try {
      document.getSelection()?.selectAllChildren(words);
      openContextMenu({ x: 0, y: 0 }, [{ label: "Copy", run: vi.fn() }]);
      flushSync();
      expect(document.activeElement).toBe(items()[0]);
      expect(String(document.getSelection())).toBe("Selected words");
      press("Escape");
      flushSync();
      expect(document.activeElement).toBe(origin);
      expect(String(document.getSelection())).toBe("Selected words");
    } finally {
      document.removeEventListener("focusin", clear);
    }
  });

  it("closes on Escape or a press outside, giving focus back", () => {
    openContextMenu({ x: 0, y: 0, returnFocus: origin }, [{ label: "Copy", run: vi.fn() }]);
    flushSync();
    press("Escape");
    flushSync();
    expect(document.querySelector("[role=menu]")).toBeNull();
    expect(document.activeElement).toBe(origin);

    openContextMenu({ x: 0, y: 0, returnFocus: origin }, [{ label: "Copy", run: vi.fn() }]);
    flushSync();
    document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
    flushSync();
    expect(document.querySelector("[role=menu]")).toBeNull();
    expect(document.activeElement).toBe(origin);
  });
});

describe("menu helpers", () => {
  it("makes an item of a registered command, and knows the menu keys", async () => {
    const run = vi.fn();
    const off = registerCommand({ id: "test.find", title: "Find in file", keys: "Mod+F", run });
    const item = commandItem("test.find", "Find");
    off();
    expect(item).toMatchObject({ label: "Find", keys: "Mod+F" });
    await item?.run();
    expect(run).toHaveBeenCalledOnce();
    expect(isMenuKey(new KeyboardEvent("keydown", { code: "F10", shiftKey: true }))).toBe(true);
    expect(isMenuKey(new KeyboardEvent("keydown", { code: "ContextMenu" }))).toBe(true);
    expect(isMenuKey(new KeyboardEvent("keydown", { code: "F10" }))).toBe(false);
  });
});

describe("clampToViewport", () => {
  const viewport = { width: 800, height: 600 };
  const size = { width: 200, height: 100 };
  it("keeps the point when the menu fits, and stays inside the window otherwise", () => {
    expect(clampToViewport(10, 20, size, viewport)).toEqual({ x: 10, y: 20 });
    expect(clampToViewport(790, 20, size, viewport)).toEqual({ x: 596, y: 20 });
    // Near the bottom it opens upwards from the point.
    expect(clampToViewport(10, 580, size, viewport)).toEqual({ x: 10, y: 480 });
    expect(clampToViewport(10, 50, { width: 200, height: 700 }, viewport)).toEqual({ x: 10, y: 4 });
  });
});
