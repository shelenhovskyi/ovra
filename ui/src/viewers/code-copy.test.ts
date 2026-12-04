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
