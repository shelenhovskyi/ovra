import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import ItemTasks from "./ItemTasks.svelte";
import { listItems } from "./items";

let app: Record<string, unknown> | null = null;

afterEach(() => {
  if (app) unmount(app);
  app = null;
  document.body.replaceChildren();
});

const items = listItems("Found:\n\n1. Race in watch.rs\n2. Slow test\n3. Typo in README");
const button = () => document.querySelector<HTMLButtonElement>("[data-testid=agent-items-start]");
const line = () => document.querySelector("[data-testid=agent-items-line]")?.textContent;

function pick(...ns: number[]) {
  const boxes = [...document.querySelectorAll<HTMLInputElement>("[data-testid=agent-items] input")];
  for (const n of ns) boxes[n - 1]?.click();
  flushSync();
}

it("starts the ticked items in their order and says how many wait for a free agent", () => {
  const onstart = vi.fn();
  app = mount(ItemTasks, { target: document.body, props: { items, free: 2, why: null, started: null, onstart } });
  expect([...document.querySelectorAll(".title")].map((t) => t.textContent)).toEqual([
    "Race in watch.rs",
    "Slow test",
    "Typo in README",
  ]);
  expect(button()?.textContent).toBe("Start all");
  pick(3, 1);
  expect(button()?.textContent).toBe("Start 1 and 3");
  pick(2);
  expect(line()).toBe("2 start now, 1 waits for a free agent.");
  button()?.click();
  expect(onstart).toHaveBeenCalledWith([1, 2, 3]);
});

it("starts every item with one press when none is ticked", () => {
  const onstart = vi.fn();
  app = mount(ItemTasks, { target: document.body, props: { items, free: 3, why: null, started: null, onstart } });
  button()?.click();
  expect(onstart).toHaveBeenCalledWith([1, 2, 3]);
});

it("shows each item's first sentence and the rest on Details", () => {
  const long = listItems(
    "1. Copy handler on the chat strip. It builds clean HTML from the selection.\n   - no classes\n2. Context menu: Copy and Copy as Markdown",
  );
  app = mount(ItemTasks, {
    target: document.body,
    props: { items: long, free: 2, why: null, started: null, onstart: () => undefined },
  });
  expect([...document.querySelectorAll(".title")].map((t) => t.textContent)).toEqual([
    "Copy handler on the chat strip",
    "Context menu",
  ]);
  expect(document.querySelector(".more")).toBeNull();
  document.querySelector<HTMLButtonElement>("[aria-label='Details of item 1']")?.click();
  flushSync();
  expect(document.querySelector(".more")?.textContent).toBe("It builds clean HTML from the selection.\n• no classes");
});

it("Ask about these hands over the items as the card shows them", () => {
  const onask = vi.fn();
  app = mount(ItemTasks, {
    target: document.body,
    props: { items, free: 2, why: null, started: null, onstart: () => undefined, onask },
  });
  document.querySelector<HTMLButtonElement>("[data-testid=agent-items-ask]")?.click();
  expect(onask).toHaveBeenCalledWith(
    "About the items of your last answer that I can start as separate tasks:\n1. Race in watch.rs\n2. Slow test\n3. Typo in README\n\n",
  );
});

it("says what started instead of the list", () => {
  app = mount(ItemTasks, {
    target: document.body,
    props: { items, free: 2, why: null, started: [1, 2, 3], onstart: () => undefined },
  });
  expect(line()).toContain("Started items 1, 2 and 3");
  expect(button()).toBeNull();
});

it("says what started by itself in one line, with Undo", () => {
  const onundo = vi.fn();
  app = mount(ItemTasks, {
    target: document.body,
    props: { items: items.slice(0, 1), free: 2, why: null, started: [1], auto: true, onstart: () => undefined, onundo },
  });
  expect(line()).toBe("Started “Race in watch.rs” as its own task.");
  expect(document.querySelector("h4")).toBeNull();
  document.querySelector<HTMLButtonElement>("[data-testid=agent-items-undo]")?.click();
  expect(onundo).toHaveBeenCalled();
});
