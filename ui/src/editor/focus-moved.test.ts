import { afterEach, expect, test } from "vitest";
import { focusMoved } from "./focus-moved";

afterEach(() => document.body.replaceChildren());

function add(tag: string, parent: Element = document.body): HTMLElement {
  return parent.appendChild(document.createElement(tag));
}

test("focus taken to a field or a button while the file loaded stays there", () => {
  const [result, field, confirm, editor] = [add("button"), add("input"), add("button"), add("div")];
  expect(focusMoved(result, field, editor)).toBe(true);
  expect(focusMoved(result, confirm, editor)).toBe(true);
});

test("focus that stayed, went to the page or into the editor does not count", () => {
  const [result, editor] = [add("button"), add("div")];
  const text = add("div", editor);
  expect(focusMoved(result, result, editor)).toBe(false);
  expect(focusMoved(result, null, editor)).toBe(false);
  expect(focusMoved(result, document.body, editor)).toBe(false);
  expect(focusMoved(result, text, editor)).toBe(false);
});
