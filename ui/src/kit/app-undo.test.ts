import { afterEach, describe, expect, it, vi } from "vitest";
import { offerUndo, undoLast } from "./app-undo";

const offs: (() => void)[] = [];
afterEach(() => {
  for (const off of offs.splice(0)) off();
  document.body.replaceChildren();
});

describe("app undo", () => {
  it("runs the newest offer once, then the one before it", () => {
    const first = vi.fn();
    const second = vi.fn();
    offs.push(offerUndo({ run: first }), offerUndo({ run: second }));
    expect(undoLast(document)).toBe(true);
    expect(undoLast(document)).toBe(true);
    expect(undoLast(document)).toBe(false);
    expect(second).toHaveBeenCalledOnce();
    expect(first).toHaveBeenCalledOnce();
  });

  it("forgets a withdrawn offer and waits on a busy one", () => {
    const gone = vi.fn();
    const busy = vi.fn();
    offs.push(offerUndo({ run: busy, busy: () => true }));
    offerUndo({ run: gone })();
    expect(undoLast(document)).toBe(true);
    expect(busy).not.toHaveBeenCalled();
    expect(gone).not.toHaveBeenCalled();
  });

  it("keeps only the last few", () => {
    const oldest = vi.fn();
    offs.push(offerUndo({ run: oldest }));
    for (let i = 0; i < 5; i++) offs.push(offerUndo({ run: () => {} }));
    while (undoLast(document));
    expect(oldest).not.toHaveBeenCalled();
  });

  it("behind an open dialog takes only the dialog's own", () => {
    const dialog = document.createElement("div");
    dialog.setAttribute("aria-modal", "true");
    const line = document.createElement("p");
    dialog.append(line);
    document.body.append(dialog);
    const inside = vi.fn();
    const behind = vi.fn();
    offs.push(offerUndo({ run: inside, where: () => line }), offerUndo({ run: behind }));
    expect(undoLast(document)).toBe(true);
    expect(undoLast(document)).toBe(false);
    expect(inside).toHaveBeenCalledOnce();
    expect(behind).not.toHaveBeenCalled();
  });
});
