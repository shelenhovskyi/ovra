import { flushSync, mount, unmount } from "svelte";
import { expect, it } from "vitest";
import Masked from "./Masked.svelte";

it("draws a step's output with its access codes hidden, its characters and spaces as they were", () => {
  const pre = document.createElement("pre");
  document.body.append(pre);
  const props = $state({ text: "GET https://h.example/?code=0uR9SaDIjpjf\n  done" });
  const shown = mount(Masked, { target: pre, props });
  expect(pre.textContent).toBe(props.text);
  const secret = pre.querySelector(".secret") as HTMLElement;
  expect(secret.textContent).toBe("0uR9SaDIjpjf");
  expect(secret.getAttribute("role")).toBe("button");

  // A new value never arrives shown because the one before it was.
  secret.dataset.shown = "";
  props.text = "GET https://h.example/?code=bM_c1c2CUtSr\n  done";
  flushSync();
  expect(pre.querySelector(".secret")?.textContent).toBe("bM_c1c2CUtSr");
  expect("shown" in (pre.querySelector(".secret") as HTMLElement).dataset).toBe(false);
  unmount(shown);
  pre.remove();
});
