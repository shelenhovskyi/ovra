import { createRawSnippet, flushSync, mount, unmount } from "svelte";
import { expect, it, vi } from "vitest";
import Announcer from "./Announcer.svelte";
import { announce } from "./announce.svelte";
import Cut from "./Cut.svelte";
import Popover from "./Popover.svelte";
import ResultLine from "./ResultLine.svelte";

function host(html = ""): HTMLElement {
  const target = document.createElement("div");
  target.innerHTML = html;
  document.body.append(target);
  return target;
}

it("a result line is plain text that takes the focus", () => {
  const target = host();
  const line = mount(ResultLine, { target, props: { text: "Kept just now. Nothing else needs you." } });
  flushSync();
  const p = target.querySelector("p");
  expect([p?.textContent, p?.tabIndex, p?.getAttribute("role")]).toEqual([
    "Kept just now. Nothing else needs you.",
    -1,
    "status",
  ]);
  expect(document.activeElement).toBe(p);
  expect(target.querySelector("button, a, input")).toBeNull();
  unmount(line);
  target.remove();
});

it("the announcer reads out each message politely, the same one twice too", () => {
  const target = host();
  const announcer = mount(Announcer, { target });
  const region = target.querySelector("[aria-live='polite']");
  announce("Allowed. 2 more wait for you.");
  flushSync();
  const first = region?.firstElementChild;
  expect(region?.textContent?.trim()).toBe("Allowed. 2 more wait for you.");
  announce("Allowed. 2 more wait for you.");
  flushSync();
  expect(region?.textContent?.trim()).toBe("Allowed. 2 more wait for you.");
  expect(region?.firstElementChild).not.toBe(first);
  unmount(announcer);
  target.remove();
});

it("cut text keeps all of it in the tooltip, and its end in sight when cut in the middle", () => {
  const target = host();
  const path = "crates/core/src/orchestration/review/after_keep.rs";
  const end = mount(Cut, { target, props: { text: "Rename the  token\nfamily" } });
  const middle = mount(Cut, { target, props: { text: path, middle: true } });
  const [first, second] = [...target.querySelectorAll<HTMLElement>(".cut")];
  expect([first?.title, first?.textContent, first?.querySelector(".tail")]).toEqual([
    "Rename the  token\nfamily",
    "Rename the token family",
    null,
  ]);
  expect([second?.title, second?.textContent, second?.querySelector(".tail")?.textContent]).toEqual([
    path,
    path,
    "fter_keep.rs",
  ]);
  unmount(end);
  unmount(middle);
  target.remove();
});

it("a popover takes the focus, covers the rest, closes innermost first and gives the focus back", () => {
  const page = host(
    `<button id="opener">Needs you</button><div id="live" aria-live="polite"></div><div id="at"></div>`,
  );
  const find = (id: string) => document.getElementById(id) as HTMLElement;
  const content = (html: string) => createRawSnippet(() => ({ render: () => html }));
  const inert = (...ids: string[]) => ids.map((id) => find(id).hasAttribute("inert"));
  const [closeOuter, closeInner] = [vi.fn(), vi.fn()];
  find("opener").focus();

  const outer = mount(Popover, {
    target: find("at"),
    props: {
      label: "Needs you",
      onclose: closeOuter,
      children: content(`<div><button id="row">Open</button><div id="more"></div></div>`),
    },
  });
  flushSync();
  expect(find("at").querySelector("[role='dialog']")?.getAttribute("aria-label")).toBe("Needs you");
  expect(document.activeElement).toBe(find("row"));
  expect(inert("opener", "live", "at")).toEqual([true, false, false]);

  const inner = mount(Popover, {
    target: find("more"),
    props: { label: "More", onclose: closeInner, children: content(`<p id="words">No buttons here.</p>`) },
  });
  flushSync();
  const menu = find("more").querySelector<HTMLElement>("[role='dialog']");
  expect([document.activeElement === menu, ...inert("row")]).toEqual([true, true]);

  // Escape, from inside or with the focus lost, closes the inner one only.
  menu?.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true, cancelable: true }));
  document.body.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true, cancelable: true }));
  expect([closeInner.mock.calls.length, closeOuter.mock.calls.length]).toEqual([2, 0]);
  unmount(inner);
  expect([document.activeElement, ...inert("row", "opener")]).toEqual([find("row"), false, true]);

  // A press inside does nothing; one outside closes.
  find("row").dispatchEvent(new Event("pointerdown", { bubbles: true }));
  expect(closeOuter).not.toHaveBeenCalled();
  document.body.dispatchEvent(new Event("pointerdown", { bubbles: true }));
  expect(closeOuter).toHaveBeenCalledOnce();
  unmount(outer);
  expect([document.activeElement, ...inert("opener")]).toEqual([find("opener"), false]);
  page.remove();
});

it("Tab goes round inside a popover", () => {
  const page = host(`<button id="opener">Open</button><div id="at"></div>`);
  const find = (id: string) => document.getElementById(id) as HTMLElement;
  const popover = mount(Popover, {
    target: find("at"),
    props: {
      label: "Tell",
      onclose: () => {},
      children: createRawSnippet(() => ({
        render: () =>
          `<div><textarea id="first"></textarea><button id="gone" hidden>Gone</button><button id="last">Send</button></div>`,
      })),
    },
  });
  flushSync();
  const tab = (shiftKey = false) =>
    document.activeElement?.dispatchEvent(
      new KeyboardEvent("keydown", { code: "Tab", shiftKey, bubbles: true, cancelable: true }),
    );
  find("last").focus();
  tab();
  expect(document.activeElement).toBe(find("first"));
  tab(true);
  expect(document.activeElement).toBe(find("last"));
  unmount(popover);
  page.remove();
});
