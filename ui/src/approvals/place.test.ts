import { afterEach, expect, test } from "vitest";
import { placeIn } from "./place.svelte";

afterEach(() => {
  document.body.replaceChildren();
});

test("a moved section keeps the focus it had, there and back", () => {
  const home = document.createElement("div");
  const slot = document.createElement("div");
  const node = document.createElement("section");
  const card = document.createElement("div");
  card.tabIndex = 0;
  node.append(card);
  home.append(node);
  document.body.append(home, slot);
  card.focus();

  const undo = placeIn(slot)(node);
  expect(slot.contains(node)).toBe(true);
  expect(document.activeElement).toBe(card);

  if (typeof undo === "function") undo();
  expect(home.contains(node)).toBe(true);
  expect(document.activeElement).toBe(card);
});
