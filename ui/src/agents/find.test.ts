import { afterEach, expect, it, vi } from "vitest";
import { ConversationFind, findRanges, listenForFind, reveal } from "./find.svelte";

afterEach(() => {
  document.body.replaceChildren();
});

function page(html: string): HTMLElement {
  const root = document.createElement("div");
  root.innerHTML = html;
  document.body.append(root);
  return root;
}

it("finds every match in any case, and leaves out controls and words for screen readers only", () => {
  const root = page(
    `<p>Fix the Export. export again</p><button data-find-skip>Export</button><span class="visually-hidden">export</span><pre>EXPORT</pre>`,
  );
  const ranges = findRanges(root, "export");
  expect(ranges.map((r) => [r.startContainer.parentElement?.localName, r.startOffset, r.toString()])).toEqual([
    ["p", 8, "Export"],
    ["p", 16, "export"],
    ["pre", 0, "EXPORT"],
  ]);
  // Regex characters are words like any other.
  expect(findRanges(page("<p>a.b axb</p>"), "a.b")).toHaveLength(1);
  expect(findRanges(root, "")).toEqual([]);
});

it("opens the folds that hide a match, but not for a match in a fold's own line", () => {
  const root = page(
    `<details id="outer"><summary>Ran npm test</summary><details id="inner"><summary>step</summary><pre>needle</pre></details></details><details id="line"><summary>needle here</summary><p>x</p></details><p id="folded" hidden data-find-reveal>needle</p>`,
  );
  const [deep, inLine, folded] = findRanges(root, "needle");
  const opened = vi.fn();
  root.querySelector("#folded")?.addEventListener("findreveal", opened);
  reveal(root, deep?.startContainer as Node);
  expect([...root.querySelectorAll("details")].map((d) => d.open)).toEqual([true, true, false]);
  reveal(root, inLine?.startContainer as Node);
  expect(root.querySelector<HTMLDetailsElement>("#line")?.open).toBe(false);
  reveal(root, folded?.startContainer as Node);
  expect(opened).toHaveBeenCalledOnce();
});

it("counts the matches, steps round the end and says where it is", async () => {
  const root = page("<p>one two one</p><details><summary>x</summary><p>one</p></details>");
  const find = new ConversationFind(() => root);
  await find.show();
  expect(find.label).toBe("");
  find.setQuery("one");
  expect([find.label, find.count]).toEqual(["1 of 3", 3]);
  find.step(-1);
  expect(find.label).toBe("3 of 3");
  // The third is in a fold: it opens.
  expect(root.querySelector("details")?.open).toBe(true);
  find.step(1);
  expect(find.label).toBe("1 of 3");
  find.setQuery("none");
  expect(find.label).toBe("No results");
  find.step(1);
  expect(find.index).toBe(-1);
  find.close();
  expect([find.open, find.count]).toEqual([false, 0]);
});

it("draws what the conversation keeps undrawn before the first search, and counts again as text comes", async () => {
  vi.useFakeTimers();
  try {
    const root = page("<p>alpha</p>");
    const prepare = vi.fn(() => {
      root.insertAdjacentHTML("afterbegin", "<p>older alpha</p>");
    });
    const find = new ConversationFind(() => root, prepare);
    find.query = "alpha";
    await find.show();
    expect([prepare.mock.calls.length, find.count]).toEqual([1, 2]);
    root.insertAdjacentHTML("beforeend", "<p>new alpha</p>");
    await vi.advanceTimersByTimeAsync(200);
    expect(find.count).toBe(3);
    // Mod+F again only puts the focus back in the bar.
    const asks = find.focusAsk;
    await find.show();
    expect([prepare.mock.calls.length, find.focusAsk]).toEqual([1, asks + 1]);
    find.close();
  } finally {
    vi.useRealTimers();
  }
});

it("opens on Mod+F with the focus on the page or nowhere, on any layout, and leaves the side's own Find alone", () => {
  const scope = page('<input id="reply">');
  const side = page('<input id="editor">');
  const find = new ConversationFind(() => scope);
  const stop = listenForFind(() => scope, find, false);
  const press = (target: EventTarget, init: KeyboardEventInit) => {
    const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  };
  scope.querySelector<HTMLInputElement>("#reply")?.focus();
  // Ctrl+F on a Ukrainian layout types a Cyrillic letter: matched by the key's place.
  expect(press(document.activeElement ?? document, { key: "\u0430", code: "KeyF", ctrlKey: true })).toBe(true);
  expect(find.open).toBe(true);
  find.close();
  side.querySelector<HTMLInputElement>("#editor")?.focus();
  expect(press(document.activeElement ?? document, { key: "f", code: "KeyF", ctrlKey: true })).toBe(false);
  expect(find.open).toBe(false);
  (document.activeElement as HTMLElement | null)?.blur();
  expect(press(document.body, { key: "f", code: "KeyF", ctrlKey: true, shiftKey: true })).toBe(false);
  expect(press(document.body, { key: "f", code: "KeyF", ctrlKey: true })).toBe(true);
  expect(find.open).toBe(true);
  stop();
  find.close();
});
