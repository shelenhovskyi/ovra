import { expect, it } from "vitest";
import { rowDigit } from "./row-keys";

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
