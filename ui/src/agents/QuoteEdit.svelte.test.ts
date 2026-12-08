import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import QuoteEdit from "./QuoteEdit.svelte";

let app: ReturnType<typeof mount> | undefined;
afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  document.body.innerHTML = "";
});

function open(text: string): HTMLTextAreaElement {
  app = mount(QuoteEdit, {
    target: document.body,
    props: {
      quote: { label: "Pasted text", from: null, text },
      left: 0,
      bottom: 80,
      onsave() {},
      onunquote() {},
      onclose() {},
    },
  });
  flushSync();
  const field = document.querySelector("textarea");
  if (!field) throw new Error("no words field");
  return field;
}

it("opens long pasted words a line a row, so all of them show at once", () => {
  const lines = Array.from({ length: 25 }, (_, i) => `line ${i + 1}`).join("\n");
  expect(open(lines).rows).toBe(25);
});

it("keeps short words at eight rows and very long ones at forty", () => {
  expect(open("one line").rows).toBe(8);
  if (app) unmount(app);
  app = undefined;
  expect(open(Array.from({ length: 300 }, () => "x").join("\n")).rows).toBe(40);
});
