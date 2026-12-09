import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import QuoteEdit from "./QuoteEdit.svelte";

let app: ReturnType<typeof mount> | undefined;
afterEach(() => {
  if (app) unmount(app);
  app = undefined;
  document.body.innerHTML = "";
});

type Calls = { saved: { from: string | null; text: string }[]; unquoted: string[]; closed: number };

function open(text: string, calls?: Calls): HTMLTextAreaElement {
  app = mount(QuoteEdit, {
    target: document.body,
    props: {
      quote: { label: "Pasted text", from: null, text },
      left: 0,
      bottom: 80,
      onsave: (next) => calls?.saved.push(next),
      onunquote: (words) => calls?.unquoted.push(words),
      onclose: () => {
        if (calls) calls.closed++;
      },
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

function edit(field: HTMLTextAreaElement, words: string): void {
  field.value = words;
  field.dispatchEvent(new Event("input", { bubbles: true }));
  flushSync();
}

const fresh = (): Calls => ({ saved: [], unquoted: [], closed: 0 });

it("makes the edited words the person's text, not the pasted ones", () => {
  const calls = fresh();
  edit(open("pasted\nwords", calls), "edited words");
  const button = [...document.querySelectorAll("button")].find((b) => b.textContent === "Make it my text");
  button?.click();
  expect(calls.unquoted).toEqual(["edited words"]);
});

it("keeps edited words when it closes without Done, and just closes when nothing changed", () => {
  const calls = fresh();
  edit(open("pasted", calls), "edited");
  document.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  expect(calls.saved).toEqual([{ from: null, text: "edited" }]);
  expect(calls.closed).toBe(0);
  if (app) unmount(app);
  const other = fresh();
  open("pasted", other);
  document.dispatchEvent(new KeyboardEvent("keydown", { code: "Escape", bubbles: true }));
  expect(other).toEqual({ saved: [], unquoted: [], closed: 1 });
});
