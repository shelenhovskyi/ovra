import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Request, SandboxCheck } from "../lib/protocol";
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

async function show(
  trusted = true,
  configItems = 1,
  sandbox?: SandboxCheck,
  quiet = false,
  pane: "safety" | "folders" = "safety",
) {
  const core = new FakePolicyCore();
  const config = { current: { fingerprint: "f", items: Array.from({ length: configItems }, () => ({})) } };
  core.rules.set("p1", [{ tool: "WebFetch", action: "deny" }]);
  if (quiet) core.quiet.add("p1");
  const report = sandbox && { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox };
  // Settings' other reads find nothing here.
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> =>
      request.method.startsWith("policy.")
        ? core.call(request)
        : request.method === "agents.project_config"
          ? Promise.resolve({ type: "agents.project_config", data: config })
          : request.method === "setup.check" && report
            ? Promise.resolve({ type: "setup.report", data: report })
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
  openSettings(pane);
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

it("disables the levels that need the sandbox when this computer has none, and links to Setup check", async () => {
  const { $ } = await show(true, 1, { state: "unavailable", reason: "bubblewrap is not installed" });
  expect($<HTMLInputElement>("safety-ask")?.disabled).toBe(false);
  expect($<HTMLInputElement>("safety-commands")?.disabled).toBe(true);
  expect($<HTMLInputElement>("safety-own")?.disabled).toBe(true);
  expect($("safety-no-sandbox")?.textContent).toContain("These need the sandbox, which this computer does not have.");
  expect($("safety-no-sandbox")?.textContent).not.toContain("no effect");
  $("safety-open-setup")?.click();
  await settle();
  expect(settings.pane).toBe("setup");
});

it("keeps a saved upper level visible and says it has no effect on a Mac", async () => {
  const mac = { state: "unavailable", reason: "the macOS sandbox has not been tested on a Mac yet" } as const;
  const { $ } = await show(true, 1, mac, true);
  expect($<HTMLInputElement>("safety-own")?.checked).toBe(true);
  expect($<HTMLInputElement>("safety-own")?.disabled).toBe(true);
  expect($("safety-no-sandbox")?.textContent).toContain(
    "These need the sandbox. The Mac sandbox is not on yet. Your choice has no effect here.",
  );
  expect($("safety-still-asks")).toBeNull();
  expect($("safety-risk")).toBeNull();
});

it("leaves the levels on under a sandbox quiet mode trusts", async () => {
  const { $ } = await show(true, 1, { state: "available", name: "bubblewrap", gaps: [], quiet: true });
  expect($<HTMLInputElement>("safety-own")?.disabled).toBe(false);
  expect($("safety-no-sandbox")).toBeNull();
});

it("lets the person opt in to rules without a sandbox, with the risk beside it", async () => {
  const mac = { state: "unavailable", reason: "the macOS sandbox has not been tested on a Mac yet" } as const;
  const { core, target, $ } = await show(true, 1, mac, true);
  const box = () => $<HTMLInputElement>("safety-unsandboxed");
  expect(box()?.checked).toBe(false);
  expect(box()?.getAttribute("aria-describedby")).toBe("safety-unsandboxed-risk");
  expect(target.querySelector("#safety-unsandboxed-risk")?.textContent).toContain("not contained");
  box()?.click();
  await settle();
  expect(core.unsandboxed.has("p1")).toBe(true);
  // The rules and the level stay as they were.
  expect(core.rules.get("p1")).toEqual([{ tool: "WebFetch", action: "deny" }]);
  expect(core.quiet.has("p1")).toBe(true);
  expect(box()?.checked).toBe(true);
  expect($<HTMLInputElement>("safety-own")?.disabled).toBe(false);
  expect($("safety-no-sandbox")).toBeNull();
  expect($("safety-still-asks")?.textContent).toContain("Without a sandbox");
  box()?.click();
  await settle();
  expect(core.unsandboxed.has("p1")).toBe(false);
});

it("offers no opt-in where a trusted sandbox works", async () => {
  const { $ } = await show(true, 1, { state: "available", name: "bubblewrap", gaps: [], quiet: true });
  expect($("safety-unsandboxed")).toBeNull();
});

it("names a folder outside the project at a level, changes it and removes it, keeping the other rules", async () => {
  const { core, target, $ } = await show(true, 1, undefined, false, "folders");
  const path = $<HTMLInputElement>("safety-folder-path");
  const add = () => target.querySelector<HTMLFormElement>("[data-testid=safety-folders] form");
  if (!path) throw new Error("no path field");

  path.value = "/Users/me";
  path.dispatchEvent(new Event("input"));
  add()?.requestSubmit();
  await settle();
  expect($("safety-folder-error")?.textContent).toContain("below your home folder");
  expect(core.rules.get("p1")).toHaveLength(1);

  path.value = "/Users/me/Projects/docs";
  path.dispatchEvent(new Event("input"));
  add()?.requestSubmit();
  await settle();
  expect($("safety-folder-error")).toBeNull();
  expect(core.rules.get("p1")).toEqual([
    { tool: "WebFetch", action: "deny" },
    { tool: "ReadFolder", match: "/Users/me/Projects/docs", action: "auto" },
    { tool: "WriteFolder", match: "/Users/me/Projects/docs", action: "deny" },
  ]);
  expect($("safety-folder")?.textContent).toContain("/Users/me/Projects/docs");
  expect(path.value).toBe("");

  const level = $<HTMLSelectElement>("safety-folder-level");
  expect(level?.getAttribute("aria-label")).toBe("Access to docs");
  if (!level) throw new Error("no level");
  level.value = "ask_write";
  level.dispatchEvent(new Event("change", { bubbles: true }));
  await settle();
  expect(core.rules.get("p1")).toEqual([
    { tool: "WebFetch", action: "deny" },
    { tool: "ReadFolder", match: "/Users/me/Projects/docs", action: "auto" },
  ]);

  $<HTMLButtonElement>("safety-folder-remove")?.click();
  await settle();
  expect(core.rules.get("p1")).toEqual([{ tool: "WebFetch", action: "deny" }]);
  expect($("safety-folder")).toBeNull();
});

it("counts the folders on Safety's Folders row", async () => {
  const { core, $ } = await show();
  expect($("safety-open-folders")?.textContent).toBe("Folders");
  core.rules.set("p1", [{ tool: "ReadFolder", match: "/Users/me/Projects/docs", action: "auto" }]);
  core.emit({ type: "policy.changed", data: { project: "p1" } });
  await settle();
  expect($("safety-open-folders")?.textContent).toBe("Folders1");
});
