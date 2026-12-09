import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import MessageBar from "./MessageBar.svelte";

afterEach(() => {
  document.body.innerHTML = "";
});

it("is one Tab stop: arrows move along the capsule, and R, E and + press Reply, Edit and React", () => {
  const onreply = vi.fn();
  const onedit = vi.fn();
  const app = mount(MessageBar, {
    target: document.body,
    props: { sourceOf: () => null, onreact: () => {}, onreply, onedit },
  });
  flushSync();
  const buttons = [...document.querySelectorAll<HTMLButtonElement>("[data-testid$=-message]")];
  const ids = () => buttons.filter((b) => b.tabIndex === 0).map((b) => b.dataset.testid);
  expect(buttons.map((b) => b.dataset.testid)).toEqual([
    "react-message",
    "reply-message",
    "copy-message",
    "edit-message",
  ]);
  expect(ids()).toEqual(["react-message"]);

  const key = (code: string, shiftKey = false) =>
    document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { code, shiftKey, bubbles: true }));
  buttons[0]?.focus();
  key("ArrowRight");
  expect(document.activeElement).toBe(buttons[1]);
  expect(ids()).toEqual(["reply-message"]);
  key("ArrowLeft");
  key("ArrowLeft");
  expect(document.activeElement).toBe(buttons[3]);

  key("KeyR");
  expect(onreply).toHaveBeenCalledOnce();
  key("KeyE");
  expect(onedit).toHaveBeenCalledOnce();
  key("Equal", true);
  flushSync();
  expect(document.querySelector("[data-testid=react-message]")?.getAttribute("aria-expanded")).toBe("true");
  unmount(app);
});
