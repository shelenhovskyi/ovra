import { afterEach, describe, expect, it, vi } from "vitest";
import { appUndoAt, editKeysFor, installEditKeys } from "./edit-keys";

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

  it("leaves them to the system on the rest of the page too, where selected text is copied, but for the app's undo", () => {
    const box = add('<button>Go</button><div tabindex="0">A conversation</div><input type="checkbox">');
    for (const el of box.children) expect(editKeysFor(el), el.outerHTML).toBe("acvx");
    expect(editKeysFor(null)).toBe("acvx");
  });

  it("keeps the letters a place handles on the page for the page", () => {
    const box = add(
      '<div role="tree" data-page-keys="acvxz"><div role="treeitem" tabindex="0"></div><input type="text"></div>' +
        '<button data-page-keys="c">changed.ts</button>',
    );
    expect(editKeysFor(box.querySelector("[role=treeitem]"))).toBe("");
    // Renaming a file in the tree is typing in a field.
    expect(editKeysFor(box.querySelector("[role=tree] input"))).toBe("acvxz");
    expect(editKeysFor(box.querySelector("button"))).toBe("avx");
  });

  it("keeps select all in a conversation's log on the page, and a field in it the system's", () => {
    const box = add('<div role="log" tabindex="-1" data-page-keys="a"><p>Ran ls</p><textarea></textarea></div>');
    expect(editKeysFor(box.querySelector("[role=log]"))).toBe("cvx");
    expect(editKeysFor(box.querySelector("textarea"))).toBe("acvxz");
  });

  it("keeps the terminal's copy and the code editor's select all and undo on the page", () => {
    const box = add(
      '<div class="xterm"><textarea></textarea></div>' +
        '<div class="cm-editor"><div class="cm-content" contenteditable="true"></div><div class="cm-panels"><input type="text"></div></div>',
    );
    expect(editKeysFor(box.querySelector(".xterm textarea"))).toBe("avxz");
    expect(editKeysFor(box.querySelector(".cm-content"))).toBe("cvx");
    // Its find field is a text field like any other.
    expect(editKeysFor(box.querySelector(".cm-panels input"))).toBe("acvxz");
  });
});

describe("appUndoAt", () => {
  it("is the app's undo outside text fields, the editor, the terminal and the file tree", () => {
    const box = add(
      '<button>Go</button><textarea></textarea><div class="xterm"><textarea></textarea></div>' +
        '<div class="cm-content" contenteditable="true"></div><div role="tree" data-page-keys="acvxz"><div tabindex="0"></div></div>',
    );
    expect(appUndoAt(null)).toBe(true);
    expect(appUndoAt(box.querySelector("button"))).toBe(true);
    for (const at of ["textarea", ".xterm textarea", ".cm-content", "[role=tree] div"])
      expect(appUndoAt(box.querySelector(at)), at).toBe(false);
  });
});

describe("installEditKeys", () => {
  it("says the keys as focus moves, once per change", () => {
    const box = add('<textarea></textarea><div tabindex="0" data-page-keys="acvxz"></div><button>Go</button>');
    const [area, tree, button] = [...box.children] as HTMLElement[];
    const sent: string[] = [];
    const off = installEditKeys(window, (keys) => sent.push(keys));
    area?.focus();
    tree?.focus();
    button?.focus();
    tree?.focus();
    tree?.blur();
    off();
    tree?.focus();
    expect(sent).toEqual(["acvx", "acvxz", "", "acvx", "", "acvx"]);
  });

  it("keeps the place's keys while the window is in the background", () => {
    const box = add('<div tabindex="0" data-page-keys="acvxz"></div>');
    const tree = box.firstElementChild as HTMLElement;
    const sent: string[] = [];
    tree.focus();
    const off = installEditKeys(window, (keys) => sent.push(keys));
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    tree.blur();
    hasFocus.mockRestore();
    off();
    expect(sent).toEqual([""]);
  });
});
