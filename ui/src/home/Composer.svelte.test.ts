import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { listCommands } from "../keys/commands";
import { Workspace } from "../shell/workspace.svelte";
import TestHost from "./TestHost.svelte";

let app: Record<string, unknown> | null = null;
const target = document.body.appendChild(document.createElement("div"));

// jsdom has no layout: the Coordinator field's height never changes there.
vi.stubGlobal(
  "ResizeObserver",
  class {
    observe() {}
    unobserve() {}
    disconnect() {}
  },
);

afterEach(() => {
  if (app) unmount(app);
  app = null;
});

async function settle() {
  for (let i = 0; i < 3; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

it("opens from Mod+N in its place, starts on Enter, then is empty with the focus kept, and the card is in Working", async () => {
  // Other files may leave sessions of p1 archived in this browser.
  localStorage.clear();
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();

  const column = target.querySelector('[data-column="needs"]');
  expect(column?.querySelector(".closed")?.textContent).toContain("What should be done?");
  await listCommands()
    .find((c) => c.id === "agents.new_session")
    ?.run();
  await settle();
  const field = column?.querySelector<HTMLTextAreaElement>("textarea");
  expect(document.activeElement).toBe(field);

  if (!field) throw new Error("no field");
  field.value = "Add a health check endpoint";
  field.dispatchEvent(new Event("input", { bubbles: true }));
  field.dispatchEvent(new KeyboardEvent("keydown", { code: "Enter", bubbles: true }));
  await settle();
  expect(core.sent("orchestration.start")).toHaveLength(1);
  expect(field.value).toBe("");
  expect(document.activeElement).toBe(field);
  expect([...target.querySelectorAll('[data-column="working"] [data-card] .title')].map((e) => e.textContent)).toEqual([
    "Add a health check endpoint",
  ]);

  // The line over the field names the whole task and stays; the focus stays in the field.
  const notice = column?.querySelector(".notice");
  expect(notice?.querySelector("p")?.textContent).toBe('Started "Add a health check endpoint"');
  expect(document.activeElement).toBe(field);

  // Back after a break: one line says what ended meanwhile.
  const start = Date.now();
  const clock = vi.spyOn(Date, "now").mockReturnValue(start + 11 * 60_000);
  core.status("s1", { state: "stopped" });
  await settle();
  window.dispatchEvent(new PointerEvent("pointerdown"));
  await settle();
  expect(column?.querySelector(".notice p")?.textContent).toBe(
    "While you were away, Add a health check endpoint stopped.",
  );
  clock.mockRestore();

  [...(column?.querySelectorAll<HTMLElement>(".notice button") ?? [])]
    .find((b) => b.textContent === "Dismiss")
    ?.click();
  flushSync();
  expect(column?.querySelector(".notice")).toBeNull();
});
