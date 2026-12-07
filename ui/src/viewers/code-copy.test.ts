import { afterEach, expect, it, vi } from "vitest";
import { addCopyButtons } from "./code-copy";
import { renderMarkdown } from "./markdown";

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  document.body.replaceChildren();
});

it("copies a whole code block, says Copied for a moment, and adds one button per block", async () => {
  vi.useFakeTimers();
  const writeText = vi.fn(async () => {});
  vi.stubGlobal("navigator", { clipboard: { writeText } });
  const root = document.createElement("div");
  const long = `npm run build -- ${"--flag ".repeat(40)}`;
  root.innerHTML = renderMarkdown(`Run:\n\n\`\`\`sh\n${long}\necho done\n\`\`\`\n\n\`\`\`\nplain\n\`\`\``);
  document.body.append(root);
  addCopyButtons(root);
  addCopyButtons(root);
  const buttons = [...root.querySelectorAll<HTMLButtonElement>(".md-code > button.code-copy")];
  expect(buttons.map((b) => b.textContent)).toEqual(["Copy", "Copy"]);
  // Find in the conversation skips the button's word.
  expect(buttons[0]?.hasAttribute("data-find-skip")).toBe(true);

  buttons[0]?.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(writeText).toHaveBeenCalledWith(`${long}\necho done`);
  expect(buttons[0]?.textContent).toBe("Copied");
  await vi.advanceTimersByTimeAsync(1500);
  expect(buttons[0]?.textContent).toBe("Copy");

  buttons[1]?.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(writeText).toHaveBeenLastCalledWith("plain");
});

it("wraps plain-text blocks, and gives a code block that holds more than it shows a Show all that wraps it", () => {
  const seen: (() => void)[] = [];
  vi.stubGlobal(
    "ResizeObserver",
    class {
      constructor(private readonly cb: () => void) {}
      observe(): void {
        seen.push(this.cb);
      }
    },
  );
  const root = document.createElement("div");
  root.innerHTML = renderMarkdown("```\nnotes\n```\n\n```text\nmore notes\n```\n\n```ts\nconst a = 1;\n```");
  document.body.append(root);
  const frames = [...root.querySelectorAll<HTMLElement>(".md-code")];
  expect(frames.map((f) => "wrap" in f.dataset)).toEqual([true, true, false]);

  addCopyButtons(root);
  const code = frames[2] as HTMLElement;
  const pre = code.querySelector("pre") as HTMLElement;
  // Wider than its box: the block says it holds more, and CSS shows the button.
  Object.defineProperty(pre, "scrollWidth", { value: 900 });
  Object.defineProperty(pre, "clientWidth", { value: 600 });
  for (const cb of seen) cb();
  expect("more" in code.dataset).toBe(true);
  expect("more" in (frames[0] as HTMLElement).dataset).toBe(false);

  const all = code.querySelector<HTMLButtonElement>(":scope > button.code-all") as HTMLButtonElement;
  expect([all.textContent, all.ariaExpanded]).toEqual(["Show all", "false"]);
  all.click();
  expect("open" in code.dataset).toBe(true);
  expect([all.textContent, all.ariaExpanded]).toEqual(["Show less", "true"]);
  all.click();
  expect("open" in code.dataset).toBe(false);
  expect(all.textContent).toBe("Show all");
});
