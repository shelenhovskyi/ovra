import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { LineComment } from "../lib/protocol";
import { diffLayout } from "../viewers/side-by-side.svelte";
import HunkDiff from "./HunkDiff.svelte";

let app: Record<string, unknown> | null = null;
afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

const PATCH = "@@ -1,2 +1,3 @@\n keep\n-old\n+new\n+more\n";

it("reaches a line from the keyboard, and gives the focus back to it once the comment is added", async () => {
  const said: LineComment[] = [];
  app = mount(HunkDiff, {
    target: document.body,
    props: {
      patch: PATCH,
      path: "a.ts",
      discard: true,
      busy: false,
      kept: new Set<string>(),
      comments: [],
      onkeep: () => {},
      ondiscard: () => {},
      oncomment: (c: LineComment) => said.push(c),
      onuncomment: () => {},
    },
  });
  flushSync();
  // A lone part says where it starts, quietly; each line carries one number.
  expect(document.querySelector("[data-testid=hunk-place]")?.textContent?.trim()).toBe("Lines 1–3");
  const numbers = [...document.querySelectorAll<HTMLButtonElement>("[data-line-no]")];
  expect(numbers.map((b) => b.textContent?.trim())).toEqual(["1", "2", "2", "3"]);
  // One Tab stop per part: its first changed line.
  expect(numbers.map((b) => b.tabIndex)).toEqual([-1, 0, -1, -1]);
  numbers[1]?.focus();
  numbers[1]?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  expect(document.activeElement).toBe(numbers[2]);
  numbers[2]?.click();
  flushSync();
  await Promise.resolve();
  const box = document.querySelector<HTMLTextAreaElement>("textarea");
  expect(document.activeElement).toBe(box);
  if (box) {
    box.value = "Name it better";
    box.dispatchEvent(new Event("input", { bubbles: true }));
  }
  box?.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", ctrlKey: true, bubbles: true }));
  flushSync();
  await Promise.resolve();
  expect(said).toEqual([{ path: "a.ts", line: 2, text: "Name it better" }]);
  expect(document.activeElement?.getAttribute("aria-label")).toBe("Comment on added line 2");
});

it("shows old beside new when side by side is chosen and the pane is wide, with comments and part actions as inline", async () => {
  const width = Object.getOwnPropertyDescriptor(HTMLElement.prototype, "clientWidth");
  Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 1000 });
  diffLayout.side = true;
  try {
    const said: LineComment[] = [];
    app = mount(HunkDiff, {
      target: document.body,
      props: {
        patch: PATCH,
        path: "a.ts",
        discard: true,
        busy: false,
        kept: new Set<string>(),
        comments: [],
        onkeep: () => {},
        ondiscard: () => {},
        oncomment: (c: LineComment) => said.push(c),
        onuncomment: () => {},
      },
    });
    flushSync();
    const rows = [...document.querySelectorAll(".pair")].map((pair) =>
      [...pair.children].map((cell) => cell.querySelector(".code")?.textContent ?? ""),
    );
    // The removed line beside the first added one; the unchanged line on both sides.
    expect(rows).toEqual([
      ["keep", "keep"],
      ["old", "new"],
      ["", "more"],
    ]);
    // Each line once for the keyboard and a screen reader: the unchanged line's copy is only seen.
    const numbers = [...document.querySelectorAll<HTMLButtonElement>("[data-line-no]")];
    expect(numbers.map((b) => b.getAttribute("aria-label"))).toEqual([
      "Comment on unchanged line 1",
      "Comment on removed line 2",
      "Comment on added line 2",
      "Comment on added line 3",
    ]);
    numbers[3]?.click();
    flushSync();
    await Promise.resolve();
    const box = document.querySelector<HTMLTextAreaElement>("textarea");
    if (box) {
      box.value = "Why more?";
      box.dispatchEvent(new Event("input", { bubbles: true }));
    }
    document.querySelector<HTMLFormElement>("form.write")?.requestSubmit();
    flushSync();
    expect(said).toEqual([{ path: "a.ts", line: 3, text: "Why more?" }]);
    // A narrow pane stays inline.
    Object.defineProperty(HTMLElement.prototype, "clientWidth", { configurable: true, get: () => 500 });
    if (app) unmount(app);
    app = mount(HunkDiff, {
      target: document.body,
      props: {
        patch: PATCH,
        path: "a.ts",
        discard: true,
        busy: false,
        kept: new Set<string>(),
        comments: [],
        onkeep: () => {},
        ondiscard: () => {},
        oncomment: () => {},
        onuncomment: () => {},
      },
    });
    flushSync();
    expect(document.querySelector(".pair")).toBeNull();
  } finally {
    diffLayout.side = false;
    if (width) Object.defineProperty(HTMLElement.prototype, "clientWidth", width);
    else Reflect.deleteProperty(HTMLElement.prototype, "clientWidth");
  }
});
