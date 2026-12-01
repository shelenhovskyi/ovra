import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it, vi } from "vitest";
import { FakeAgentCore } from "../agents/fake-core";
import { agentPrefs } from "../agents/prefs.svelte";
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
  expect(column?.querySelector(".closed")?.textContent).toContain("Tell the Coordinator what to do");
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

it("offers other repositories only when Extras turns them on and there is another project to link", async () => {
  localStorage.clear();
  agentPrefs.multiRepo = true;
  const core = new FakeAgentCore();
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target.querySelector<HTMLButtonElement>('[data-column="needs"] .closed')?.click();
  await settle();
  const chip = () => target.querySelector('[data-column="needs"] [title="Other repositories this task changes too"]');
  // One repository: nothing to link, no chip.
  expect(chip()).toBeNull();
  if (app) unmount(app);

  core.projects.push({ id: "p2", name: "api", root: "/api", last_opened_ms: null, trusted: false });
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  target.querySelector<HTMLButtonElement>('[data-column="needs"] .closed')?.click();
  await settle();
  expect(chip()?.textContent).toBe("demo");
  agentPrefs.multiRepo = false;
});

it("opens Settings on Agents from the signed-out line under the field", async () => {
  const { settingsWindow } = await import("../settings/window.svelte");
  const { settings } = await import("../settings/panes.svelte");
  const core = new FakeAgentCore();
  core.setup = { ...core.setup, state: { state: "signed_out" } };
  core.accounts = core.accounts.map((a) => ({ ...a, setup: core.setup }));
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "demo", root: "/demo", last_opened_ms: null, trusted: false };
  app = mount(TestHost, { target, props: { transport: core, workspace } });
  await settle();
  await listCommands()
    .find((c) => c.id === "agents.new_session")
    ?.run();
  await settle();
  settings.pane = "general";
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Open Settings")?.click();
  expect([settingsWindow.open, settings.pane]).toEqual([true, "agents"]);
  settingsWindow.close(false);
});
