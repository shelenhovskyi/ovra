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

it("saves the prefix rule only from its menu, and takes the rule out again with Undo", async () => {
  const core = new FakeAgentCore();
  const rule = { tool: "Bash", match: "cargo test", action: "auto" as const };
  let rules = [{ ...rule, from_approval: true as const, added_ms: 1 }];
  const call = core.call.bind(core);
  core.call = (async (request: Parameters<typeof call>[0]) => {
    if (request.method === "policy.get") return { type: "policy.policy", data: { rules } };
    if (request.method === "policy.set") {
      rules = request.params.policy.rules as typeof rules;
      return { type: "policy.policy", data: { rules } };
    }
    return call(request);
  }) as typeof core.call;
  app = mount(BoxHost, { target, props: { transport: core } });
  await settle();
  core.ask({
    id: "q1",
    session: "s1",
    project: "p1",
    tool: "Bash",
    input: { command: "cargo test -p core" },
    title: null,
    always: { tool: "Bash", match: "cargo test -p core", action: "auto", exact: true },
    always_prefix: rule,
  });
  await settle(ARM_MS);
  const box = target.querySelector<HTMLElement>("[data-testid=approval-box]");
  expect(box?.querySelector("[data-testid=approval-always]")?.textContent).toBe(
    "Always allow exactly this command in demo",
  );
  box?.querySelector<HTMLButtonElement>("[data-testid=approval-always-more]")?.click();
  await settle();
  box?.querySelector<HTMLButtonElement>("[data-testid=approval-always-prefix]")?.click();
  await settle();
  expect(core.sent("permissions.answer").map((c) => c.params)).toEqual([
    { id: "q1", decision: "allow", always: true, prefix: true },
  ]);
  expect(box?.querySelector("[role=status]")?.textContent).toContain("Allowed and saved as a prefix rule");

  box?.querySelector<HTMLButtonElement>("[data-testid=approval-undo-rule]")?.click();
  await settle();
  expect(rules).toEqual([]);
  expect(box?.querySelector("[role=status]")?.textContent).toBe(
    "Allowed once. The rule is removed: next time it asks again.",
  );
});
