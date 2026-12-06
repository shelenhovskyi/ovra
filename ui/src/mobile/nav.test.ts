import { expect, it } from "vitest";
import { arrive, goBack } from "./nav";

/** A history of hash entries: links push, back pops. */
function fakeHistory() {
  const stack: { state: unknown }[] = [{ state: null }];
  let at = 0;
  const entries = {
    get state() {
      return stack[at]?.state ?? null;
    },
    replaceState(state: unknown) {
      stack[at] = { state };
    },
    back() {
      at = Math.max(0, at - 1);
    },
    push() {
      stack.splice(at + 1);
      stack.push({ state: null });
      at += 1;
    },
  };
  return entries;
}

it("goes back where the person came from, and follows the link on the screen the app opened on", () => {
  const h = fakeHistory();
  let depth = arrive(h, null);
  expect(depth).toBe(0);
  expect(goBack(h)).toBe(false);
  h.push();
  depth = arrive(h, depth);
  h.push();
  depth = arrive(h, depth);
  expect(depth).toBe(2);
  expect(goBack(h)).toBe(true);
  // The entry returned to keeps its own depth.
  expect(arrive(h, depth)).toBe(1);
  expect(goBack(h)).toBe(true);
  expect(arrive(h, 1)).toBe(0);
  expect(goBack(h)).toBe(false);
});
