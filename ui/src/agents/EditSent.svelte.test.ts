import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import EditSent from "./EditSent.svelte";

afterEach(() => {
  document.body.innerHTML = "";
});

it("gives focus back to the message's Edit button once the field closes", async () => {
  document.body.innerHTML = `<ul><li data-entry="e1" tabindex="-1"><span id="slot"></span></li></ul>`;
  const slot = document.getElementById("slot") as HTMLElement;
  const app = mount(EditSent, { target: slot, props: { text: "Hi", onsave() {}, oncancel() {} } });
  flushSync();
  expect(document.activeElement?.tagName).toBe("TEXTAREA");
  unmount(app);
  // The line is drawn anew with its bar, as the caller does after Save or Cancel.
  const li = document.querySelector("li") as HTMLElement;
  li.innerHTML = `<button data-testid="edit-message">Edit</button>`;
  await new Promise((done) => requestAnimationFrame(done));
  expect(document.activeElement).toBe(li.querySelector("button"));
});
