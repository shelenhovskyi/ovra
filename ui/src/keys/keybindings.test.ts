import { afterEach, describe, expect, it, vi } from "vitest";
import { keyBindings } from "./bindings.svelte";
import { registerCommand } from "./commands";
import { installKeybindings, runMenuCommand } from "./keybindings";

const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const cleanup of cleanups.splice(0)) cleanup();
});

function keydown(init: KeyboardEventInit): KeyboardEvent {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  document.body.dispatchEvent(event);
  return event;
}

describe("keybindings", () => {
  it("runs a command by the keys the person chose and keeps its old keys from the menu bar", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.save", title: "Save", keys: "Mod+S", run }));
    cleanups.push(installKeybindings(window, true, false));
    keyBindings.set("t.save", "Mod+Alt+S", "Mod+S");
    cleanups.push(() => keyBindings.resetAll());

    const old = keydown({ key: "s", code: "KeyS", metaKey: true });
    expect(run).not.toHaveBeenCalled();
    expect(old.defaultPrevented).toBe(true);
    keydown({ key: "\u00df", code: "KeyS", metaKey: true, altKey: true });
    expect(run).toHaveBeenCalledOnce();
  });

  it("runs the command bound to the pressed shortcut and prevents the default", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.save", title: "Save", keys: "Mod+S", run }));
    cleanups.push(installKeybindings(window, false));

    const event = keydown({ key: "s", code: "KeyS", ctrlKey: true });
    expect(run).toHaveBeenCalledOnce();
    expect(event.defaultPrevented).toBe(true);

    const plain = keydown({ key: "s", code: "KeyS" });
    expect(run).toHaveBeenCalledOnce();
    expect(plain.defaultPrevented).toBe(false);
  });

  it("runs settings, servers and git by physical key on a Ukrainian layout, Git on Ctrl on a Mac", () => {
    const run = vi.fn();
    for (const [id, keys] of [
      ["t.settings", "Mod+,"],
      ["t.servers", "Mod+Alt+S"],
      ["t.git", "Ctrl+Shift+G"],
    ] as const)
      cleanups.push(registerCommand({ id, title: id, keys, run: () => run(id) }));
    cleanups.push(installKeybindings(window, true, false));
    keydown({ key: "\u0431", code: "Comma", metaKey: true });
    // Option turns S into another character; the physical key still counts.
    keydown({ key: "\u00df", code: "KeyS", metaKey: true, altKey: true });
    keydown({ key: "\u041f", code: "KeyG", ctrlKey: true, shiftKey: true });
    keydown({ key: "G", code: "KeyG", metaKey: true, shiftKey: true });
    expect(run.mock.calls).toEqual([["t.settings"], ["t.servers"], ["t.git"]]);
  });

  it("leaves keys that a focused widget already handled", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.save", title: "Save", keys: "Mod+S", run }));
    cleanups.push(installKeybindings(window, false));
    const widget = document.createElement("div");
    document.body.append(widget);
    cleanups.push(() => widget.remove());
    widget.addEventListener("keydown", (event) => event.preventDefault());
    widget.dispatchEvent(
      new KeyboardEvent("keydown", { key: "s", code: "KeyS", ctrlKey: true, bubbles: true, cancelable: true }),
    );
    expect(run).not.toHaveBeenCalled();
  });

  it("ignores malformed shortcuts and stops listening when uninstalled", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.bad", title: "Bad", keys: "Hyper+S", run }));
    cleanups.push(registerCommand({ id: "t.ok", title: "Ok", keys: "Mod+S", run }));
    const uninstall = installKeybindings(window, false);
    uninstall();
    keydown({ key: "s", code: "KeyS", ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
  });

  it("reports a failing command instead of throwing", async () => {
    const error = vi.spyOn(console, "error").mockImplementation(() => {});
    cleanups.push(() => error.mockRestore());
    cleanups.push(
      registerCommand({
        id: "t.fail",
        title: "Fail",
        keys: "F2",
        run: () => Promise.reject(new Error("boom")),
      }),
    );
    cleanups.push(installKeybindings(window, false));
    keydown({ key: "F2", code: "F2" });
    await vi.waitFor(() => expect(error).toHaveBeenCalledWith("command t.fail failed", expect.any(Error)));
  });

  it("uses the browser-safe stand-in in a browser tab and the original in the desktop window", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.close", title: "Close tab", keys: "Mod+W", run }));
    const uninstallBrowser = installKeybindings(window, false, true);
    keydown({ key: "w", code: "KeyW", ctrlKey: true });
    expect(run).not.toHaveBeenCalled();
    keydown({ key: "w", code: "KeyW", altKey: true });
    expect(run).toHaveBeenCalledOnce();
    uninstallBrowser();

    cleanups.push(installKeybindings(window, false, false));
    keydown({ key: "w", code: "KeyW", ctrlKey: true });
    expect(run).toHaveBeenCalledTimes(2);
  });

  it("leaves AltGr to type its character on Windows, though it arrives as Ctrl+Alt", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.edit", title: "Edit", keys: "Alt+Mod+E", run }));
    cleanups.push(installKeybindings(window, false, false));
    const euro = keydown({ key: "€", code: "KeyE", ctrlKey: true, altKey: true, modifierAltGraph: true });
    expect(run).not.toHaveBeenCalled();
    expect(euro.defaultPrevented).toBe(false);
    keydown({ key: "e", code: "KeyE", ctrlKey: true, altKey: true });
    expect(run).toHaveBeenCalledOnce();
  });

  it("runs a command picked in the menu bar once, even when the window also reports its shortcut", () => {
    vi.useFakeTimers();
    cleanups.push(() => vi.useRealTimers());
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.files", title: "Files", keys: "Mod+Shift+E", run }));
    cleanups.push(installKeybindings(window, true, false));

    runMenuCommand("t.files");
    expect(run).toHaveBeenCalledTimes(1);
    // The shortcut runs it; the menu item's accelerator for the same press does not.
    keydown({ key: "E", code: "KeyE", metaKey: true, shiftKey: true });
    runMenuCommand("t.files");
    expect(run).toHaveBeenCalledTimes(2);
    // A pick a moment later is the person's own.
    vi.advanceTimersByTime(600);
    keydown({ key: "E", code: "KeyE", metaKey: true, shiftKey: true });
    vi.advanceTimersByTime(600);
    runMenuCommand("t.files");
    expect(run).toHaveBeenCalledTimes(4);
    runMenuCommand("t.missing");
  });

  it("does not run a menu echo of keys a focused widget handled", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.find", title: "Find", keys: "Mod+F", run }));
    cleanups.push(installKeybindings(window, true, false));
    const widget = document.createElement("div");
    document.body.append(widget);
    cleanups.push(() => widget.remove());
    widget.addEventListener("keydown", (event) => event.preventDefault());
    widget.dispatchEvent(
      new KeyboardEvent("keydown", { key: "f", code: "KeyF", metaKey: true, bubbles: true, cancelable: true }),
    );
    runMenuCommand("t.find");
    expect(run).not.toHaveBeenCalled();
  });

  it("runs only a modal dialog's own commands while it is open", () => {
    const run = vi.fn();
    cleanups.push(registerCommand({ id: "t.split", title: "Split", keys: "Mod+\\", run: () => run("split") }));
    cleanups.push(registerCommand({ id: "palette.files", title: "Files", keys: "Mod+P", run: () => run("files") }));
    cleanups.push(installKeybindings(window, false, false));
    const dialog = document.createElement("div");
    dialog.setAttribute("role", "dialog");
    dialog.setAttribute("aria-modal", "true");
    document.body.append(dialog);
    cleanups.push(() => dialog.remove());

    // The close question: nothing behind it runs, and the browser does not get the key either.
    const split = keydown({ key: "\\", code: "Backslash", ctrlKey: true });
    keydown({ key: "p", code: "KeyP", ctrlKey: true });
    runMenuCommand("t.split");
    expect([run.mock.calls, split.defaultPrevented]).toEqual([[], true]);

    // The palette: its own commands switch its mode.
    dialog.dataset.commands = "palette.";
    keydown({ key: "\\", code: "Backslash", ctrlKey: true });
    keydown({ key: "p", code: "KeyP", ctrlKey: true });
    // Settings names its own commands and the palette's.
    dialog.dataset.commands = "settings. t.";
    keydown({ key: "\\", code: "Backslash", ctrlKey: true });
    dialog.remove();
    keydown({ key: "\\", code: "Backslash", ctrlKey: true });
    expect(run.mock.calls).toEqual([["files"], ["split"], ["split"]]);
  });
});
