import { expect, it } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import type { SessionId } from "../lib/protocol";
import type { Need } from "../needs/queue";
import { attentionOf } from "./attention";
import { pressedKeys } from "./keys";
import { OutsidePrefs } from "./prefs.svelte";

const core = new FakeAgentCore();
const fix = core.addSession("p1", "Fix login", { state: "failed", message: "exit 1" });
const sort = core.addSession("p1", "  ", { state: "working" });
const queued = core.addSession("p1", "Later", { state: "queued" });
const gone = core.addSession("p1", "Closed one", { state: "working" });

const failed = (lead: SessionId): Need => ({
  what: "failed",
  message: "exit 1",
  key: `failed:${lead}`,
  kind: "failed",
  lead,
  session: lead,
  task: null,
  since: null,
});

it("lists each waiting thing as its task and what waits, and counts the agents at work", () => {
  const attention = attentionOf([failed(fix.id), failed(sort.id)], [fix, sort, queued, gone], new Set([gone.id]), {
    icon: true,
    badge: false,
  });
  expect(attention).toEqual({
    icon: true,
    badge: false,
    // Queued has not begun; the closed one is hidden.
    working: 1,
    needs: [
      { key: `failed:${fix.id}`, title: "Fix login · Failed: exit 1" },
      { key: `failed:${sort.id}`, title: "Untitled task · Failed: exit 1" },
    ],
  });
});

it("records the physical keys, whatever the layout", () => {
  const press = (code: string, mods: Partial<KeyboardEvent> = {}) => ({
    code,
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  });
  expect(pressedKeys(press("Space", { altKey: true }), true)).toBe("Alt+Space");
  // A Ukrainian layout types a Cyrillic letter on KeyK: the key is still K.
  expect(pressedKeys(press("KeyK", { metaKey: true, shiftKey: true }), true)).toBe("Mod+Shift+K");
  expect(pressedKeys(press("KeyK", { ctrlKey: true, altKey: true }), true)).toBe("Ctrl+Alt+K");
  expect(pressedKeys(press("KeyK", { ctrlKey: true, altKey: true }), false)).toBe("Mod+Alt+K");
  expect(pressedKeys(press("F5", { altKey: true }), false)).toBe("Alt+F5");
  expect(pressedKeys(press("Digit1", { altKey: true }), false)).toBe("Alt+1");
  // Only modifiers so far, no modifier, the Windows key, keys a shortcut cannot use.
  expect(pressedKeys(press("AltLeft", { altKey: true }), true)).toBeNull();
  expect(pressedKeys(press("KeyK"), true)).toBeNull();
  expect(pressedKeys(press("KeyK", { metaKey: true, altKey: true }), false)).toBeNull();
  expect(pressedKeys(press("Enter", { altKey: true }), true)).toBeNull();
  expect(pressedKeys(press("F13", { altKey: true }), true)).toBeNull();
});

it("keeps the menu-bar icon and shortcut off and the badge on until the person chooses", () => {
  const kept = new Map<string, string>();
  const storage = { getItem: (k: string) => kept.get(k) ?? null, setItem: (k: string, v: string) => kept.set(k, v) };
  const prefs = new OutsidePrefs(storage);
  expect([prefs.icon, prefs.badge, prefs.shortcut]).toEqual([false, true, null]);
  prefs.icon = true;
  prefs.badge = false;
  prefs.shortcutError = "Another app uses Alt+Space.";
  prefs.shortcut = "Alt+Space";
  expect(prefs.shortcutError).toBeNull();
  const again = new OutsidePrefs(storage);
  expect([again.icon, again.badge, again.shortcut]).toEqual([true, false, "Alt+Space"]);
  expect(new OutsidePrefs({ getItem: () => "{", setItem: () => {} }).badge).toBe(true);
});
