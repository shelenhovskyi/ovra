import { flushSync, mount, unmount } from "svelte";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import BoxHost from "./BoxHost.svelte";
import { ARM_MS } from "./queue.svelte";

let app: Record<string, unknown> | null = null;
let target: HTMLElement;

beforeEach(() => {
  vi.useFakeTimers();
  target = document.createElement("div");
  document.body.append(target);
});

afterEach(() => {
  if (app) unmount(app);
  app = null;
  target.remove();
  vi.useRealTimers();
});

async function settle(ms = 0) {
  flushSync();
  await vi.advanceTimersByTimeAsync(ms);
  flushSync();
}

const key = (on: Element, code: string, init: KeyboardEventInit = {}) =>
  on.dispatchEvent(
    new KeyboardEvent("keydown", { code, key: code, bubbles: true, cancelable: true, ctrlKey: true, ...init }),
  );

it("answers only when meant: armed, from its own buttons or keys while it has focus, once", async () => {
  const core = new FakeAgentCore();
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  core.ask({ id: "q1", session: "s1", project: "p1", tool: "Bash", input: { command: "npm test" }, title: null });
  core.ask({ id: "q2", session: "s1", project: "p1", tool: "Bash", input: { command: "rm -rf build" }, title: null });
  await settle();
  const [first, second] = [...target.querySelectorAll<HTMLElement>("[data-testid=approval-box]")];
  const allow = () => first?.querySelector<HTMLButtonElement>("button.primary");

  // Too soon after it appeared: a click meant for something else.
  allow()?.click();
  await settle();
  expect(core.sent("permissions.answer")).toEqual([]);
  await settle(ARM_MS);

  // The keys do nothing from a text field, nor from outside the box.
  const field = target.querySelector<HTMLInputElement>("[data-testid=field]");
  field?.focus();
  key(field as Element, "Enter");
  key(document.body, "Enter");
  await settle();
  expect(core.sent("permissions.answer")).toEqual([]);

  // Inside the box they answer it, and only it.
  second?.focus();
  key(second as Element, "Backspace");
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([{ id: "q2", decision: "deny" }]);
  expect(second?.textContent).toContain("Denied. The agent looks for another way.");

  allow()?.click();
  allow()?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params.id)).toEqual(["q2", "q1"]);
  // The result line holds the buttons' place and the focus; no button is left where Allow was.
  const result = first?.querySelector("[role=status]");
  expect(result?.textContent).toBe("Allowed once. A command that ran cannot be undone.");
  expect(document.activeElement).toBe(result);
  expect(first?.querySelectorAll(".acts button")).toHaveLength(0);
  expect(first?.textContent).toContain("Wanted to run a command");
});
