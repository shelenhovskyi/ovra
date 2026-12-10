import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import { keyBindings } from "../keys/bindings.svelte";
import { listCommands, registerCommand } from "../keys/commands";
import KeyboardPane from "./KeyboardPane.svelte";

let cleanup: (() => void)[] = [];
afterEach(() => {
  for (const off of cleanup) off();
  cleanup = [];
  keyBindings.resetAll();
});

function setup(): HTMLElement {
  const target = document.createElement("div");
  document.body.append(target);
  cleanup.push(
    registerCommand({ id: "t.save", title: "Save", keys: "Mod+S", run: () => {} }),
    registerCommand({ id: "t.find", title: "Find", keys: "Mod+F", run: () => {} }),
    registerCommand({ id: "t.hint", title: "Show hint", keys: "Mod+K Mod+I", run: () => {} }),
  );
  const app = mount(KeyboardPane, { target });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  flushSync();
  return target;
}

const keysOf = (id: string) => listCommands().find((c) => c.id === id)?.keys;
const row = (target: HTMLElement, id: string) => target.querySelector<HTMLElement>(`tr[data-command="${id}"]`);

function press(target: HTMLElement, init: KeyboardEventInit): void {
  target
    .querySelector("[data-testid=keys-record]")
    ?.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init }));
  flushSync();
}

function change(target: HTMLElement, id: string): void {
  row(target, id)?.querySelector<HTMLButtonElement>("[data-testid=keys-change]")?.click();
  flushSync();
}

it("changes a command's keys, offers Reset on that row only and Reset all", () => {
  const target = setup();
  // A chord the editor handles is listed only.
  expect(row(target, "t.hint")?.querySelector("[data-testid=keys-change]")).toBeNull();
  expect(target.querySelector("[data-testid=keys-reset-all]")).toBeNull();

  change(target, "t.save");
  // Copy stays the system's: it says so and keeps listening.
  press(target, { key: "c", code: "KeyC", ctrlKey: true });
  expect(target.querySelector("[data-testid=keys-record]")?.textContent).toBe("Ctrl+C stays the system's.");
  press(target, { key: "Control", code: "ControlLeft", ctrlKey: true });
  press(target, { key: "e", code: "KeyE", ctrlKey: true, altKey: true });
  expect(keysOf("t.save")).toBe("Mod+Alt+E");
  expect(row(target, "t.save")?.querySelector("kbd")?.textContent).toBe("Ctrl+Alt+E");
  expect(row(target, "t.save")?.querySelector("[data-testid=keys-reset]")).not.toBeNull();
  expect(row(target, "t.find")?.querySelector("[data-testid=keys-reset]")).toBeNull();

  row(target, "t.save")?.querySelector<HTMLButtonElement>("[data-testid=keys-reset]")?.click();
  flushSync();
  expect(keysOf("t.save")).toBe("Mod+S");

  change(target, "t.find");
  press(target, { key: "g", code: "KeyG", ctrlKey: true });
  target.querySelector<HTMLButtonElement>("[data-testid=keys-reset-all]")?.click();
  flushSync();
  expect(keysOf("t.find")).toBe("Mod+F");
  expect(target.querySelector("[data-testid=keys-reset-all]")).toBeNull();
});

it("shows a clash with another command and swaps the keys or leaves both", () => {
  const target = setup();
  change(target, "t.save");
  press(target, { key: "f", code: "KeyF", ctrlKey: true });
  expect(row(target, "t.save")?.textContent).toContain("Ctrl+F already runs “Find”.");
  expect(keysOf("t.save")).toBe("Mod+S");
  [...(row(target, "t.save")?.querySelectorAll("button") ?? [])].find((b) => b.textContent === "Cancel")?.click();
  flushSync();
  expect(keysOf("t.save")).toBe("Mod+S");

  change(target, "t.save");
  press(target, { key: "f", code: "KeyF", ctrlKey: true });
  target.querySelector<HTMLButtonElement>("[data-testid=keys-swap]")?.click();
  flushSync();
  expect([keysOf("t.save"), keysOf("t.find")]).toEqual(["Mod+F", "Mod+S"]);
  // Escape while listening keeps the keys.
  change(target, "t.save");
  press(target, { key: "Escape", code: "Escape" });
  expect(target.querySelector("[data-testid=keys-record]")).toBeNull();
  expect(keysOf("t.save")).toBe("Mod+F");
});
