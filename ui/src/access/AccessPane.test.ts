import { flushSync, mount, unmount } from "svelte";
import { afterEach, expect, it } from "vitest";
import type { Request } from "../lib/protocol";
import type { Transport } from "../lib/transport";
import { FakePolicyCore } from "../policy/fake-policy";
import { openSettings } from "../settings/commands";
import TestHost from "../settings/TestHost.svelte";
import { settingsWindow } from "../settings/window.svelte";
import { Workspace } from "../shell/workspace.svelte";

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

it("on a Mac without a sandbox: says so, asks for the yes to levels apart from saved answers and commands, and removes a saved answer with Undo", async () => {
  const core = new FakePolicyCore();
  const saved = { tool: "Bash", match: "cargo test", action: "auto", from_approval: true, added_ms: 1 } as const;
  core.rules.set("p1", [saved]);
  core.suggested.add("p1");
  const sandbox = { state: "unavailable", reason: "The macOS sandbox has not been tested yet." };
  const report = { agents: [], git: { state: "skipped" }, gh: { state: "skipped" }, sandbox };
  const transport: Transport = {
    call: ((request: Request): Promise<unknown> =>
      request.method.startsWith("policy.")
        ? core.call(request)
        : request.method === "setup.check"
          ? Promise.resolve({ type: "setup.report", data: report })
          : new Promise(() => {})) as unknown as Transport["call"],
    onEvent: (listener) => core.onEvent(listener),
    onStatus: (listener) => core.onStatus(listener),
  };
  const target = document.createElement("div");
  document.body.append(target);
  const workspace = new Workspace();
  workspace.project = { id: "p1", name: "spark", root: "/spark", last_opened_ms: null, trusted: true };
  const app = mount(TestHost, { target, props: { transport, workspace, board: true } });
  cleanup.push(() => {
    unmount(app);
    target.remove();
  });
  openSettings("access");
  await settle();
  const $ = <T extends HTMLElement>(id: string) => target.querySelector<T>(`[data-testid=${id}]`);

  // The Full access box no longer names the project: the heading does.
  expect($("access-menu")?.textContent).toContain("New tasks in spark start with");
  // The core chose Ask first here (the stored switches): it says so beside it.
  expect($("access-level-ask_first")?.textContent).toContain("Suggested on this Mac");
  expect($("access-sandbox")?.textContent).toBe(
    "This Mac has no sandbox. Ovra cannot limit what a command does once it runs.",
  );
  expect($("access-everything-else")?.textContent).toContain("Everything else on this computer");
  // What leaves the computer is said once, with what no sandbox means for sites (LAW-1).
  expect($("access-leaves")?.textContent).toContain("It asks your project's git remote for new commits now and then.");
  expect($("access-leaves")?.textContent).toContain(
    "This Mac has no sandbox, so an agent's command can reach any site.",
  );
  expect($("access-saved-row")?.textContent).toMatch(/Prefix rule.*anything that starts with cargo test/);
  expect($("access-saved-switch")?.getAttribute("aria-describedby")).toBeTruthy();

  // Edit files counts here only with the person's yes, which leaves saved answers off.
  $("access-level-edit_files")?.click();
  await settle();
  expect($("access-risk")?.textContent).toContain("levels work only after you say yes");
  $("access-confirm")?.click();
  await settle();
  expect([core.quiet.has("p1"), core.askCommands.has("p1"), core.unsandboxed.has("p1")]).toEqual([true, true, true]);
  expect(core.savedAnswers.get("p1")).toBe(false);
  expect($("access-level-edit_files")?.getAttribute("aria-checked")).toBe("true");
  expect($("access-commands-row")).toBeNull();

  // Work alone: the press under its risk sentence lets plain commands run; only that turns it on.
  $("access-level-work_alone")?.click();
  await settle();
  $("access-confirm")?.click();
  await settle();
  expect(core.unsandboxedCommands.has("p1")).toBe(true);
  $("access-commands-off")?.click();
  await settle();
  expect([core.unsandboxedCommands.has("p1"), core.unsandboxed.has("p1"), core.quiet.has("p1")]).toEqual([
    false,
    true,
    true,
  ]);
  expect($("access-commands-row")).toBeNull();

  target.querySelector<HTMLButtonElement>("[aria-label='Remove the answer for cargo test']")?.click();
  await settle();
  expect(core.rules.get("p1")).toEqual([]);
  expect(target.textContent).toContain("The prefix rule for cargo test is removed.");
  [...target.querySelectorAll("button")].find((b) => b.textContent === "Undo")?.click();
  await settle();
  expect(core.rules.get("p1")).toEqual([saved]);
});
