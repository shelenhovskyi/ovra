import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { FakePolicyCore } from "../policy/fake-policy";
import { Workspace } from "../shell/workspace.svelte";
import { openSettings } from "./commands";
import { settings } from "./panes.svelte";
import TestHost from "./TestHost.svelte";
import { settingsWindow } from "./window.svelte";

let cleanup: (() => void)[] = [];

afterEach(() => {
  settingsWindow.close(false);
  for (const off of cleanup) off();
  cleanup = [];
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    flushSync();
    await new Promise((resolve) => setImmediate(resolve));
  }
  flushSync();
}

async function show(trusted = true, configItems = 1) {
  const core = new FakePolicyCore();
  const config = { current: { fingerprint: "f", items: Array.from({ length: configItems }, () => ({})) } };
  core.rules.set("p1", [{ tool: "WebFetch", action: "deny" }]);
  // Settings' other reads find nothing here.
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> =>
      request.method.startsWith("policy.")
        ? core.call(request)
        : request.method === "agents.project_config"
          ? Promise.resolve({ type: "agents.project_config", data: config })
          : new Promise(() => {})) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
    onStatus: (listener) => core.onStatus(listener),
  };
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "shop", root: "/shop", last_opened_ms: null, trusted };
  const app = mount(TestHost, { target, props: { transport, workspace } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("safety");
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);
  return { core, target, $ };
}

it("sets a level by choosing only the policy's existing switches, and keeps the rules", async () => {
  const { core, $ } = await show();
  expect($<HTMLInputElement>("safety-ask")?.checked).toBe(true);
  expect($("safety-still-asks")).toBeNull();

  $<HTMLInputElement>("safety-commands")?.click();
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1")]).toEqual([true, true]);
  expect($("safety-still-asks")?.textContent).toContain("unless your rules allow them");
  expect($("safety-risk")).toBeNull();

  $<HTMLInputElement>("safety-own")?.click();
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1")]).toEqual([true, false]);
  expect($("safety-risk")?.textContent).toContain("could then run unseen");

  $<HTMLInputElement>("safety-ask")?.click();
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1")]).toEqual([false, false]);
  expect(core.rules.get("p1")).toEqual([{ tool: "WebFetch", action: "deny" }]);
});

it("shows what the core keeps when a level changed elsewhere meanwhile", async () => {
  const { core, $ } = await show();
  core.quiet.add("p1");
  $<HTMLInputElement>("safety-commands")?.click();
  await settle();
  expect($("safety-error")?.textContent).toContain("changed elsewhere");
  expect($<HTMLInputElement>("safety-own")?.checked).toBe(true);
  expect($<HTMLInputElement>("safety-commands")?.checked).toBe(false);
});

it("opens Rules, Network, Keys and Trust under Safety, with a way back", async () => {
  const { target, $ } = await show();
  const nav = () => [...target.querySelectorAll("nav button")].map((b) => b.textContent);
  expect(nav()).toContain("Safety");
  expect(nav()).not.toContain("Rules");
  expect($("safety-open-rules")?.textContent).toBe("Rules1");
  expect($("safety-open-trust")?.textContent).toBe("TrustTrusted");
  $("safety-open-rules")?.click();
  await settle();
  expect(target.querySelector("section.pane h2")?.textContent).toBe("Rules");
  expect(target.querySelector("nav [aria-current=page]")?.textContent).toBe("Safety");
  $("settings-back")?.click();
  await settle();
  expect(settings.pane).toBe("safety");
});

it("says None, not Not trusted, when the project brings no Claude settings", async () => {
  expect((await show(false, 1)).$("safety-open-trust")?.textContent).toBe("TrustNot trusted");
  settingsWindow.close(false);
  for (const off of cleanup) off();
  cleanup = [];
  expect((await show(false, 0)).$("safety-open-trust")?.textContent).toBe("TrustNone");
});

it("saves a level on Space or Enter, not as the arrows pass over it", async () => {
  const { core, $ } = await show();
  const ask = $<HTMLInputElement>("safety-ask");
  const commands = $<HTMLInputElement>("safety-commands");
  ask?.focus();
  // What a browser does on ArrowDown: the key, then the next radio is checked.
  ask?.dispatchEvent(new KeyboardEvent("keydown", { code: "ArrowDown", bubbles: true }));
  if (commands) commands.checked = true;
  commands?.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1")]).toEqual([false, false]);
  expect($("safety-pending")?.textContent).toContain("Press Space to use Ask before commands");

  commands?.dispatchEvent(new KeyboardEvent("keydown", { code: "Space", bubbles: true }));
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1")]).toEqual([true, true]);
  expect($("safety-pending")?.textContent?.trim()).toBe("");
});
