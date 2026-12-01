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
  expect(button()?.disabled).toBe(true);
  pick(3, 1);
  expect(button()?.textContent).toBe("Start 1 and 3");
  pick(2);
  expect(line()).toBe("2 start now, 1 waits for a free agent.");
  button()?.click();
  expect(onstart).toHaveBeenCalledWith([1, 2, 3]);
});

it("says what started instead of the list", () => {
  app = mount(ItemTasks, {
    target: document.body,
    props: { items, free: 2, why: null, started: [1, 2, 3], onstart: () => undefined },
  });
  expect(line()).toContain("Started items 1, 2 and 3");
  expect(button()).toBeNull();
});
