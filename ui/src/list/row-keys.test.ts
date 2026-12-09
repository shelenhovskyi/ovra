import { expect, it } from "vitest";
import { numberedRows, rowDigit } from "./row-keys";

const press = (code: string, mods: Partial<KeyboardEvent> = {}) => ({
  code,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

it("reads Cmd+digit on a Mac, Ctrl+digit elsewhere, and Alt besides in a browser tab, by the key's place", () => {
  expect(rowDigit(press("Digit3", { metaKey: true }), true, false)).toBe(3);
  expect(rowDigit(press("Digit3", { ctrlKey: true }), true, false)).toBeNull();
  expect(rowDigit(press("Digit9", { ctrlKey: true }), false, false)).toBe(9);
  expect(rowDigit(press("Digit0", { ctrlKey: true }), false, false)).toBeNull();
  expect(rowDigit(press("Digit1", { ctrlKey: true, shiftKey: true }), false, false)).toBeNull();
  expect(rowDigit(press("Digit1", { ctrlKey: true }), false, true)).toBeNull();
  expect(rowDigit(press("Digit1", { ctrlKey: true, altKey: true }), false, true)).toBe(1);
});

it("numbers the block's Coordinator row, then its task rows, leaving out rows under a fold", () => {
  const list = document.createElement("nav");
  list.innerHTML = `
    <section data-project="p0"><button data-row="coordinator:p0"></button><button data-row="x" class="row task" data-keyed></button></section>
    <section data-project="p1">
      <button data-row="coordinator:p1"></button>
      <button data-row="s1" class="row task" data-keyed></button>
      <button data-row="a1" class="part"></button>
      <button data-row="s2" class="row task" data-keyed></button>
      <button data-row="later:p1" class="fold"></button>
      <button data-row="done:p1" class="done"></button>
      <button data-row="s3" class="row task"></button>
    </section>`;
  expect(numberedRows(list, "p1", true).map((r) => r.dataset.row)).toEqual(["coordinator:p1", "s1", "s2"]);
});
