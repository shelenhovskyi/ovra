import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import PickSeveral from "./PickSeveral.svelte";

let app: ReturnType<typeof mount> | undefined;
afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  document.body.innerHTML = "";
});

it("starts with the suggested option ticked and answers with every ticked one, joined", () => {
  const onanswer = vi.fn();
  app = mount(PickSeveral, {
    target: document.body,
    props: { options: ["Apple", "Google", "Email"], recommended: 1, label: "Which sign-ins?", onanswer },
  });
  const boxes = [...document.querySelectorAll<HTMLInputElement>("input[type=checkbox]")];
  expect(boxes.map((b) => b.checked)).toEqual([false, true, false]);
  expect(document.querySelector("legend")?.textContent).toBe("Which sign-ins?");
  const answer = document.querySelector<HTMLButtonElement>("[data-testid=pick-several-answer]");
  boxes[1]?.click();
  flushSync();
  // Nothing ticked: nothing to send.
  expect(answer?.disabled).toBe(true);
  boxes[2]?.click();
  boxes[0]?.click();
  flushSync();
  answer?.click();
  // In the options' order, whatever the order of the ticks.
  expect(onanswer).toHaveBeenCalledWith("Apple; Email");
});
