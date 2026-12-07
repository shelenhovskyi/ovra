import { afterEach, describe, expect, it, vi } from "vitest";
import { editKeysFor, installEditKeys } from "./edit-keys";

function add(html: string): HTMLElement {
  const box = document.createElement("div");
  box.innerHTML = html;
  document.body.append(box);
  return box;
}

afterEach(() => {
  document.body.replaceChildren();
});

describe("editKeysFor", () => {
  it("leaves every editing key of a text field to the system", () => {
    const box = add('<textarea></textarea><input type="text"><input type="search"><div contenteditable="true"></div>');
    for (const el of box.children) expect(editKeysFor(el), el.outerHTML).toBe("acvxz");
  });

  it("keeps the keys of the rest of the page for the page", () => {
    const box = add('<div role="tree" tabindex="0"></div><button>Go</button><input type="checkbox">');
    for (const el of box.children) expect(editKeysFor(el), el.outerHTML).toBe("");
    expect(editKeysFor(null)).toBe("");
  });

  it("leaves paste only in the terminal and cut, copy and paste in the code editor", () => {
    const box = add(
      '<div class="xterm"><textarea></textarea></div><div class="cm-editor"><div class="cm-content" contenteditable="true"></div><div class="cm-panels"><input type="text"></div></div>',
    );
    expect(editKeysFor(box.querySelector(".xterm textarea"))).toBe("v");
    expect(editKeysFor(box.querySelector(".cm-content"))).toBe("cvx");
    // Its find field is a text field like any other.
    expect(editKeysFor(box.querySelector(".cm-panels input"))).toBe("acvxz");
  });

  it("keeps a field's keys while the window is in the background", () => {
    const box = add("<textarea></textarea>");
    const area = box.firstElementChild as HTMLElement;
    const sent: string[] = [];
    area.focus();
    const off = installEditKeys(window, (keys) => sent.push(keys));
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    area.blur();
    hasFocus.mockRestore();
    off();
    expect(sent).toEqual(["acvxz"]);
  });
});

describe("installEditKeys", () => {
  it("says the keys as focus moves, once per change", () => {
    const box = add('<textarea></textarea><input type="text"><button>Go</button>');
    const [area, input, button] = [...box.children] as HTMLElement[];
    const sent: string[] = [];
    const off = installEditKeys(window, (keys) => sent.push(keys));
    area?.focus();
    input?.focus();
    button?.focus();
    area?.focus();
    area?.blur();
    input?.focus();
    off();
    area?.focus();
    expect(sent).toEqual(["", "acvxz", "", "acvxz", "", "acvxz"]);
  });

  it("keeps a field's keys while the window is in the background", () => {
    const box = add("<textarea></textarea>");
    const area = box.firstElementChild as HTMLElement;
    const sent: string[] = [];
    area.focus();
    const off = installEditKeys(window, (keys) => sent.push(keys));
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    area.blur();
    hasFocus.mockRestore();
    off();
    expect(sent).toEqual(["acvxz"]);
  });
});
