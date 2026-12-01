import { expect, it } from "vitest";
import { keepPlace, keptTop } from "./scroll";

it("keeps the body's scroll per place and puts it back when that place comes back", () => {
  const node = document.createElement("div");
  const action = keepPlace(node, "s1");
  node.scrollTop = 120;
  node.dispatchEvent(new Event("scroll"));
  action.update("coordinator");
  expect(node.scrollTop).toBe(0);
  action.update("s1");
  expect(node.scrollTop).toBe(120);
  action.destroy();
  expect(keptTop("s2")).toBe(0);
});
